use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use am_library::{GitSource, SkillName};

use crate::cancel::Cancel;
use crate::error::{Error, Result};
use crate::fetch::{Fetched, Fetcher};
use crate::origin::{Origin, check_subpath, check_url};

/// How many repositories are asked at the same time. Each one is a `git` of its own.
const REPOSITORIES: usize = 4;

impl Fetcher {
    /// [`Fetcher::fetch`] for several origins, a few at the same time. Skills from the same place
    /// in a repository are fetched together. The results are in the order given.
    pub fn fetch_all(&self, origins: &[Origin], cancel: &Cancel) -> Vec<Result<Fetched>> {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (at, origin) in origins.iter().enumerate() {
            let same = groups
                .iter_mut()
                .find(|group| same_place(&origins[group[0]], origin));
            match same {
                Some(group) => group.push(at),
                None => groups.push(vec![at]),
            }
        }
        let done = on_threads(REPOSITORIES, &groups, |group| {
            let Origin::Git(remote) = &origins[group[0]] else {
                return group
                    .iter()
                    .map(|at| self.fetch(&origins[*at], cancel))
                    .collect();
            };
            let wanted: Vec<Option<&str>> = group
                .iter()
                .map(|at| match &origins[*at] {
                    Origin::Git(remote) => remote.skill.as_deref(),
                    Origin::Folder(_) => None,
                })
                .collect();
            self.fetch_git(remote, &wanted, cancel)
                .unwrap_or_else(|error| group.iter().map(|_| Err(error.clone())).collect())
        });
        let mut results: Vec<(usize, Result<Fetched>)> = groups
            .into_iter()
            .flatten()
            .zip(done.into_iter().flatten())
            .collect();
        results.sort_unstable_by_key(|(at, _)| *at);
        results.into_iter().map(|(_, result)| result).collect()
    }

    /// Runs `work` once for each repository and branch among `skills`, on a few threads, and
    /// gives each skill its result in the order given. `work` gets the sources of one group
    /// and returns a result for each of them, or one error for them all.
    pub(crate) fn by_repository<T: Send>(
        &self,
        skills: &[(SkillName, GitSource)],
        work: impl Fn(&[&GitSource]) -> Result<Vec<Result<T>>> + Sync,
    ) -> Vec<(SkillName, Result<T>)> {
        let mut results: Vec<Option<Result<T>>> = skills.iter().map(|_| None).collect();
        let mut groups: BTreeMap<(String, Option<String>), Vec<usize>> = BTreeMap::new();
        for (at, (_, source)) in skills.iter().enumerate() {
            let local = self.git.allows_file() && source.url.starts_with("file://");
            let url = if local {
                Ok(())
            } else {
                check_url(&source.url)
            };
            match url.and_then(|()| check_subpath(&source.subpath)) {
                Err(error) => results[at] = Some(Err(error.into())),
                Ok(()) => {
                    let url = source.url.trim_end_matches('/');
                    let url = url.strip_suffix(".git").unwrap_or(url).to_owned();
                    groups
                        .entry((url, source.branch.clone()))
                        .or_default()
                        .push(at);
                }
            }
        }
        let groups: Vec<Vec<usize>> = groups.into_values().collect();
        let done = on_threads(REPOSITORIES, &groups, |group| {
            let sources: Vec<&GitSource> = group.iter().map(|at| &skills[*at].1).collect();
            match work(&sources) {
                Ok(each) => each,
                Err(error) => sources.iter().map(|_| Err(error.clone())).collect(),
            }
        });
        for (group, each) in groups.iter().zip(done) {
            for (at, result) in group.iter().zip(each) {
                results[*at] = Some(result);
            }
        }
        skills
            .iter()
            .zip(results)
            .map(|((name, _), result)| (name.clone(), result.unwrap_or(Err(Error::Cancelled))))
            .collect()
    }
}

fn same_place(one: &Origin, other: &Origin) -> bool {
    match (one, other) {
        (Origin::Git(one), Origin::Git(other)) => {
            one.url == other.url && one.within == other.within
        }
        _ => false,
    }
}

/// Maps `items` on a few threads, in order. For work that waits for the network.
pub(crate) fn on_threads<I: Sync, T: Send>(
    threads: usize,
    items: &[I],
    work: impl Fn(&I) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(items.len()));
    thread::scope(|scope| {
        for _ in 0..threads.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(at) else {
                        return;
                    };
                    let result = work(item);
                    done.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((at, result));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_unstable_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, result)| result).collect()
}
