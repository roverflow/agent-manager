use std::path::{Path, PathBuf};

use am_library::GitSource;

use crate::error::ParseError;

const MANIFESTS: [&str; 2] = ["SKILL.md", "skill.md"];

/// Where skills come from, as the user typed or picked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A folder on this machine, which is a skill or holds skills.
    Folder(PathBuf),
    /// A git repository, or a part of one.
    Git(Remote),
}

/// A place in a git repository. It is made only by [`Origin::parse`] and
/// [`Origin::from_source`], so its URL is always one that is safe to hand to git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub(crate) url: String,
    pub(crate) within: Within,
    pub(crate) skill: Option<String>,
}

/// Which revision of a repository, and which folder in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within {
    /// A folder, or `""` for all of it, on the default branch or on a branch or tag.
    Ref {
        /// The branch or tag, or `None` for the default branch.
        branch: Option<String>,
        /// The folder with `/`, or empty.
        subpath: String,
    },
    /// The part of a web URL after `/tree/`: a branch or tag, which may itself hold `/`, then
    /// perhaps a folder. It is split once the remote's branches and tags are known.
    Tree(String),
}

impl Remote {
    /// What `git clone` takes. It never holds credentials.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Which revision and folder.
    #[must_use]
    pub fn within(&self) -> &Within {
        &self.within
    }

    /// The one skill named, by its folder name or the name in its `SKILL.md`.
    #[must_use]
    pub fn skill(&self) -> Option<&str> {
        self.skill.as_deref()
    }
}

impl Origin {
    /// Understands what a user typed: `owner/repo`, `owner/repo/skill`, `owner/repo@skill`,
    /// GitHub and GitLab web URLs with `/tree/<branch>/<folder>`, https and ssh git URLs,
    /// skills.sh pages, and folders that are absolute or start with `~`, which is `home`.
    ///
    /// It looks at the disk only to check that a folder exists.
    ///
    /// # Errors
    /// [`ParseError`] says what is wrong. Credentials in a URL are never repeated in it.
    pub fn parse(input: &str, home: &Path) -> Result<Self, ParseError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(ParseError::Empty);
        }
        if input.starts_with('-') {
            return Err(ParseError::OptionLike(input.to_owned()));
        }
        if let Some(rest) = input.strip_prefix('~') {
            if !rest.is_empty() && !rest.starts_with(['/', '\\']) {
                return Err(ParseError::NotAbsolute(input.to_owned()));
            }
            return folder(home.join(rest.trim_start_matches(['/', '\\'])));
        }
        if Path::new(input).is_absolute() {
            return folder(PathBuf::from(input));
        }
        if input
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
        {
            let path = Path::new(&input[7..]);
            if path.is_absolute() && path.is_dir() {
                return Ok(Self::Folder(path.to_path_buf()));
            }
            return Err(ParseError::Scheme("file".to_owned()));
        }
        if input.starts_with("./") || input.starts_with("../") || input.starts_with(".\\") {
            return Err(ParseError::NotAbsolute(input.to_owned()));
        }
        if let Some((scheme, _)) = input.split_once("::") {
            return Err(ParseError::Scheme(scheme.to_owned()));
        }
        if input.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ParseError::Unrecognised(input.to_owned()));
        }
        if let Some((scheme, rest)) = input.split_once("://") {
            return match scheme.to_ascii_lowercase().as_str() {
                "http" | "https" => web(scheme, rest),
                "ssh" => {
                    let authority = rest.split('/').next().unwrap_or_default();
                    if authority
                        .split_once('@')
                        .is_some_and(|(user, _)| user.contains(':'))
                    {
                        return Err(ParseError::Credentials);
                    }
                    Ok(remote(input.trim_end_matches('/').to_owned(), None))
                }
                other => Err(ParseError::Scheme(other.to_owned())),
            };
        }
        if is_scp_like(input) {
            return Ok(remote(input.to_owned(), None));
        }
        let first = input
            .split('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if host_kind(first.trim_start_matches("www.")) != Host::Other {
            return web("https", input);
        }
        shorthand(input)
    }

    /// The origin of an installed skill, to fetch it again or its update.
    ///
    /// # Errors
    /// When the recorded URL or folder is not one that [`Origin::parse`] would make.
    pub fn from_source(source: &GitSource) -> Result<Self, ParseError> {
        check_url(&source.url)?;
        check_subpath(&source.subpath)?;
        if let Some(branch) = &source.branch {
            check_ref(branch)?;
        }
        Ok(Self::Git(Remote {
            url: source.url.clone(),
            within: Within::Ref {
                branch: source.branch.clone(),
                subpath: source.subpath.clone(),
            },
            skill: None,
        }))
    }
}

/// Refuses a URL that git should not be given: options, other transports, credentials.
pub(crate) fn check_url(url: &str) -> Result<(), ParseError> {
    if url.starts_with('-') {
        return Err(ParseError::OptionLike(url.to_owned()));
    }
    if let Some((scheme, _)) = url.split_once("::") {
        return Err(ParseError::Scheme(scheme.to_owned()));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ParseError::Unrecognised(url.to_owned()));
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or_default();
        return match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" if authority.contains('@') => Err(ParseError::Credentials),
            "ssh"
                if authority
                    .split_once('@')
                    .is_some_and(|(user, _)| user.contains(':')) =>
            {
                Err(ParseError::Credentials)
            }
            "http" | "https" | "ssh" if !authority.is_empty() => Ok(()),
            other => Err(ParseError::Scheme(other.to_owned())),
        };
    }
    if is_scp_like(url) {
        Ok(())
    } else {
        Err(ParseError::Unrecognised(url.to_owned()))
    }
}

/// Refuses a folder that could lead out of the repository.
pub(crate) fn check_subpath(subpath: &str) -> Result<(), ParseError> {
    if subpath.is_empty() {
        return Ok(());
    }
    let bad = subpath.starts_with('/')
        || subpath.contains('\\')
        || subpath.chars().any(char::is_control)
        || subpath
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."));
    if bad {
        Err(ParseError::BadPath(subpath.to_owned()))
    } else {
        Ok(())
    }
}

fn check_ref(name: &str) -> Result<(), ParseError> {
    if name.starts_with('-') {
        return Err(ParseError::OptionLike(name.to_owned()));
    }
    check_subpath(name)?;
    if name.is_empty() || name.contains(['^', ':', '~', '?', '*', '[']) {
        return Err(ParseError::BadPath(name.to_owned()));
    }
    Ok(())
}

fn folder(path: PathBuf) -> Result<Origin, ParseError> {
    if path.is_dir() {
        Ok(Origin::Folder(path))
    } else {
        Err(ParseError::NotAFolder(path))
    }
}

fn is_scp_like(input: &str) -> bool {
    let Some((user_host, path)) = input.split_once(':') else {
        return false;
    };
    let Some((user, host)) = user_host.split_once('@') else {
        return false;
    };
    !user.is_empty() && !host.is_empty() && !host.contains('/') && !path.is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    GitHub,
    GitLab,
    SkillsSh,
    Other,
}

fn host_kind(host: &str) -> Host {
    match host {
        "github.com" => Host::GitHub,
        "gitlab.com" => Host::GitLab,
        "skills.sh" => Host::SkillsSh,
        _ => Host::Other,
    }
}

fn web(scheme: &str, rest: &str) -> Result<Origin, ParseError> {
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.contains('@') {
        return Err(ParseError::Credentials);
    }
    if authority.is_empty() {
        return Err(ParseError::Unrecognised(rest.to_owned()));
    }
    let host = authority.to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let unrecognised = || ParseError::Unrecognised(format!("{scheme}://{rest}"));
    match host_kind(host) {
        Host::GitHub => match segments.as_slice() {
            [owner, repo, rest @ ..] => {
                let url = format!("https://github.com/{owner}/{}.git", strip_git(repo));
                match rest {
                    [] => Ok(remote(url, None)),
                    ["tree", tail @ ..] if !tail.is_empty() => tree(url, tail),
                    ["blob", tail @ ..] if tail.len() > 1 => tree(url, &tail[..tail.len() - 1]),
                    _ => Err(unrecognised()),
                }
            }
            _ => Err(unrecognised()),
        },
        Host::SkillsSh => match segments.as_slice() {
            ["site", ..] => Err(ParseError::Website(format!("https://skills.sh/{path}"))),
            [owner, repo] => shorthand(&format!("{owner}/{repo}")),
            [owner, repo, skill] => shorthand(&format!("{owner}/{repo}/{skill}")),
            _ => Err(unrecognised()),
        },
        kind => {
            let at = segments.iter().position(|part| *part == "-");
            let repo = &segments[..at.unwrap_or(segments.len())];
            if repo.is_empty() {
                return Err(unrecognised());
            }
            let joined = repo.join("/");
            let url = if kind == Host::GitLab {
                format!("https://gitlab.com/{}.git", strip_git(&joined))
            } else {
                format!("{scheme}://{authority}/{joined}")
            };
            match at.map(|at| &segments[at + 1..]) {
                None => Ok(remote(url, None)),
                Some(["tree", tail @ ..]) if !tail.is_empty() => tree(url, tail),
                Some(["blob", tail @ ..]) if tail.len() > 1 => tree(url, &tail[..tail.len() - 1]),
                Some(_) => Err(unrecognised()),
            }
        }
    }
}

fn tree(url: String, tail: &[&str]) -> Result<Origin, ParseError> {
    let mut tail: Vec<String> = tail
        .iter()
        .map(|part| decode(part))
        .collect::<Result<_, _>>()?;
    if tail.len() > 1
        && tail
            .last()
            .is_some_and(|last| MANIFESTS.contains(&last.as_str()))
    {
        tail.pop();
    }
    let tail = tail.join("/");
    check_ref(&tail)?;
    Ok(Origin::Git(Remote {
        url,
        within: Within::Tree(tail),
        skill: None,
    }))
}

fn remote(url: String, skill: Option<String>) -> Origin {
    Origin::Git(Remote {
        url,
        within: Within::Ref {
            branch: None,
            subpath: String::new(),
        },
        skill,
    })
}

pub(crate) fn shorthand(input: &str) -> Result<Origin, ParseError> {
    let (head, at) = match input.split_once('@') {
        Some((head, skill)) => (head, Some(skill)),
        None => (input, None),
    };
    let parts: Vec<&str> = head.split('/').collect();
    let (owner, repo, skill) = match (parts.as_slice(), at) {
        ([owner, repo], at) => (*owner, *repo, at),
        ([owner, repo, skill], None) => (*owner, *repo, Some(*skill)),
        _ => return Err(ParseError::Unrecognised(input.to_owned())),
    };
    let segment = |part: &str| {
        !matches!(part, "" | "." | "..")
            && !part.starts_with('-')
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    if ![owner, repo].into_iter().chain(skill).all(segment) {
        return Err(ParseError::Unrecognised(input.to_owned()));
    }
    let url = format!("https://github.com/{owner}/{}.git", strip_git(repo));
    Ok(remote(url, skill.map(str::to_owned)))
}

fn strip_git(repo: &str) -> &str {
    repo.strip_suffix(".git").unwrap_or(repo)
}

fn decode(part: &str) -> Result<String, ParseError> {
    let bad = || ParseError::BadPath(part.to_owned());
    let mut bytes = Vec::with_capacity(part.len());
    let mut rest = part.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = tail.get(..2).ok_or_else(bad)?;
            let hex = std::str::from_utf8(hex).map_err(|_| bad())?;
            bytes.push(u8::from_str_radix(hex, 16).map_err(|_| bad())?);
            rest = &tail[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).map_err(|_| bad())
}

#[cfg(test)]
#[path = "origin_tests.rs"]
mod tests;
