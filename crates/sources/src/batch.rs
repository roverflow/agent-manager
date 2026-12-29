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
    /// [`Fetcher::fetch`] for several origins, a few at the same time. The results are in the
    /// order given.
    pub fn fetch_all(&self, origins: &[Origin], cancel: &Cancel) -> Vec<Result<Fetched>> {
        on_threads(REPOSITORIES, origins, |origin| self.fetch(origin, cancel))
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
