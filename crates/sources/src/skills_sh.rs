use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use am_storage::{Timestamp, write_atomic};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::batch::on_threads;
use crate::error::{Error, ParseError, Result, io_error};
use crate::origin::{Origin, shorthand};
use crate::skills_sh_pages::{parse_about, parse_page, parse_topic, push};

const SEARCH: &str = "https://skills.sh/api/search";
const POPULAR: &str = "https://www.skills.sh/";
const SEARCH_BYTES: u64 = 1 << 20;
const PAGE_BYTES: u64 = 8 << 20;
const PICTURE_BYTES: u64 = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(15);
/// How long a list of skills is reused before it is asked for again.
const LIST_AGE: Duration = Duration::from_secs(60 * 60);
/// Descriptions and pictures hardly ever change.
const DETAIL_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MAX_RESULTS: usize = 300;
/// How many small things are asked for at the same time, about as many as a browser would.
const REQUESTS: usize = 8;

/// What skills do, by [`Listing::id`].
type Descriptions = BTreeMap<String, Cached<Option<String>>>;

type Get = dyn Fn(&str, u64) -> Result<Vec<u8>> + Send + Sync;

/// The skills.sh directory of published skills.
pub struct SkillsSh {
    cache_dir: PathBuf,
    get: Box<Get>,
    /// Held while descriptions are saved, so that none are lost to others saved meanwhile.
    saving: Mutex<()>,
    /// Held while the front page is asked for, because several lists are made from it.
    asking: Mutex<()>,
}

/// A skill listed on skills.sh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The GitHub `owner/repo` it is in, or the domain of a website that publishes it.
    pub source: String,
    /// Its id within the source.
    pub skill: String,
    /// The name to show.
    pub name: String,
    /// How often it was installed, or 0 when the list does not say.
    pub installs: u64,
    /// How often it was installed in the last week, or 0 when the list does not say.
    #[serde(default)]
    pub weekly: u64,
    /// Whether it is by the makers of what it is about.
    #[serde(default)]
    pub official: bool,
    /// What it does, in a sentence, when the list says so.
    #[serde(default)]
    pub about: Option<String>,
}

/// A kind of work that skills.sh keeps a list of skills for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    /// Interfaces and taste.
    Design,
    /// React and frontend work.
    React,
    /// Next.js.
    NextJs,
    /// iOS, Android, Expo and React Native.
    Mobile,
    /// Postgres, Supabase, `MongoDB` and others.
    Databases,
    /// Tests and browser automation.
    Testing,
    /// How agents plan, debug and work together.
    Workflows,
    /// Search engines, copy and growth.
    Marketing,
}

impl Topic {
    /// Every topic, broadest first.
    pub const ALL: [Self; 8] = [
        Self::Design,
        Self::React,
        Self::NextJs,
        Self::Mobile,
        Self::Databases,
        Self::Testing,
        Self::Workflows,
        Self::Marketing,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Design => "design",
            Self::React => "react",
            Self::NextJs => "nextjs",
            Self::Mobile => "mobile",
            Self::Databases => "databases",
            Self::Testing => "testing",
            Self::Workflows => "agent-workflows",
            Self::Marketing => "marketing",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Cached<T> {
    fetched_at: Timestamp,
    value: T,
}

impl<T> Cached<T> {
    fn new(value: T) -> Self {
        Self {
            fetched_at: Timestamp::now(),
            value,
        }
    }

    fn is_fresh(&self, age: Duration) -> bool {
        let now = Timestamp::now();
        self.fetched_at >= now.minus(age) && self.fetched_at <= now
    }
}

impl SkillsSh {
    /// Talks to skills.sh over https, and keeps what it was told in `cache_dir`.
    #[must_use]
    pub fn new(cache_dir: PathBuf) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .https_only(true)
            .user_agent("agent-manager")
            .build()
            .new_agent();
        Self::with_transport(cache_dir, move |url, limit| {
            let failed = |error: ureq::Error| Error::Http {
                url: url.to_owned(),
                message: error.to_string(),
            };
            let response = agent.get(url).call().map_err(failed)?;
            response
                .into_body()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(failed)
        })
    }

    pub(crate) fn with_transport(
        cache_dir: PathBuf,
        get: impl Fn(&str, u64) -> Result<Vec<u8>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            cache_dir,
            get: Box::new(get),
            saving: Mutex::default(),
            asking: Mutex::default(),
        }
    }

    /// Skills that match `query`, most installed first, at most `limit` of them.
    ///
    /// # Errors
    /// [`Error::Http`] when skills.sh cannot be reached, [`Error::Response`] when its answer
    /// is not understood.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Listing>> {
        let limit = limit.clamp(1, MAX_RESULTS);
        let url = format!("{SEARCH}?q={}&limit={limit}", encode(query));
        let text = self.text(&url, SEARCH_BYTES)?;
        let mut found = parse_search(&text).map_err(|message| Error::Response { url, message })?;
        found.truncate(limit);
        Ok(found)
    }

    /// The skills on the front page of skills.sh, most installed first. The list is reused
    /// for an hour.
    ///
    /// # Errors
    /// As for [`SkillsSh::search`], or when the saved list cannot be read or written.
    pub fn popular(&self) -> Result<Vec<Listing>> {
        let _one = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        self.list("front", POPULAR, parse_page)
    }

    /// [`SkillsSh::popular`] as it was last saved, however long ago. Never asks skills.sh.
    ///
    /// # Errors
    /// When the saved list cannot be read.
    pub fn saved_popular(&self) -> Result<Option<Vec<Listing>>> {
        self.saved("front")
    }

    /// [`SkillsSh::topic`] as it was last saved, however long ago. Never asks skills.sh.
    ///
    /// # Errors
    /// When the saved list cannot be read.
    pub fn saved_topic(&self, topic: Topic) -> Result<Option<Vec<Listing>>> {
        self.saved(topic.slug())
    }

    /// The skills that skills.sh recommends for a kind of work, each with what it does. The
    /// list is reused for an hour.
    ///
    /// # Errors
    /// As for [`SkillsSh::popular`].
    pub fn topic(&self, topic: Topic) -> Result<Vec<Listing>> {
        let slug = topic.slug();
        self.list(slug, &format!("{POPULAR}topic/{slug}"), parse_topic)
    }

    /// Tells `each` what skills do, by position, as soon as it is known: first what is saved,
    /// then the rest in whatever order it comes. `None` is for one that does not say. One whose
    /// page cannot be had now is left out.
    ///
    /// # Errors
    /// When the saved descriptions cannot be read or written.
    pub fn about(
        &self,
        listings: &[Listing],
        each: &(dyn Fn(usize, Option<String>) + Sync),
    ) -> Result<()> {
        let path = self.cache_dir.join("skills-sh-about.json");
        let saved: Descriptions = read_cache(&path)?.unwrap_or_default();
        let mut missing = Vec::new();
        for (at, listing) in listings.iter().enumerate() {
            match saved.get(&listing.id()) {
                Some(about) if about.is_fresh(DETAIL_AGE) => each(at, about.value.clone()),
                _ => missing.push((at, listing)),
            }
        }
        let found = on_threads(REQUESTS, &missing, |(at, listing)| {
            let url = format!("{POPULAR}{}", encode_path(&listing.id()));
            let about = parse_about(&self.text(&url, PAGE_BYTES).ok()?);
            each(*at, about.clone());
            Some((listing.id(), Cached::new(about)))
        });
        let mut found = found.into_iter().flatten().peekable();
        if found.peek().is_none() {
            return Ok(());
        }
        let _one = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let mut saved: Descriptions = read_cache(&path)?.unwrap_or_default();
        saved.extend(found);
        write_cache(&path, &saved)
    }

    /// Gives `each` the pictures of GitHub accounts, PNG or JPEG, as they come. One that cannot
    /// be had now is left out.
    ///
    /// # Errors
    /// When a saved picture cannot be read or written.
    pub fn pictures(
        &self,
        owners: &BTreeSet<String>,
        each: &(dyn Fn(&str, Vec<u8>) + Sync),
    ) -> Result<()> {
        let owners: Vec<&String> = owners.iter().filter(|owner| is_account(owner)).collect();
        on_threads(REQUESTS, &owners, |owner| {
            if let Some(picture) = self.picture(owner)? {
                each(owner, picture);
            }
            Ok(())
        })
        .into_iter()
        .collect()
    }

    fn picture(&self, owner: &str) -> Result<Option<Vec<u8>>> {
        let path = self.cache_dir.join("pictures").join(owner);
        let modified = match fs::metadata(&path).and_then(|file| file.modified()) {
            Ok(modified) => Some(modified),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(io_error("inspect", path, error)),
        };
        if modified.is_some_and(|at| at.elapsed().is_ok_and(|age| age < DETAIL_AGE)) {
            let saved = fs::read(&path).map_err(|error| io_error("read", path, error))?;
            return Ok(Some(saved));
        }
        let Ok(picture) = (self.get)(
            &format!("https://github.com/{owner}.png?size=64"),
            PICTURE_BYTES,
        ) else {
            return Ok(None);
        };
        write_atomic(&path, &picture)?;
        Ok(Some(picture))
    }

    /// A list that is saved for a while. An old one is better than none when the site cannot
    /// be reached.
    fn list(&self, name: &str, url: &str, parse: fn(&str) -> Vec<Listing>) -> Result<Vec<Listing>> {
        let path = self.list_path(name);
        let saved = match read_cache::<Cached<Vec<Listing>>>(&path)? {
            Some(saved) if saved.is_fresh(LIST_AGE) => return Ok(saved.value),
            other => other,
        };
        let asked = self.text(url, PAGE_BYTES).and_then(|page| {
            let skills = parse(&page);
            if skills.is_empty() {
                return Err(Error::Response {
                    url: url.to_owned(),
                    message: "the page lists no skills".to_owned(),
                });
            }
            Ok(skills)
        });
        match (asked, saved) {
            (Ok(skills), _) => {
                let cached = Cached::new(skills);
                write_cache(&path, &cached)?;
                Ok(cached.value)
            }
            (Err(_), Some(saved)) => Ok(saved.value),
            (Err(error), None) => Err(error),
        }
    }

    fn list_path(&self, name: &str) -> PathBuf {
        self.cache_dir.join(format!("skills-sh-{name}.json"))
    }

    fn saved(&self, name: &str) -> Result<Option<Vec<Listing>>> {
        let saved: Option<Cached<Vec<Listing>>> = read_cache(&self.list_path(name))?;
        Ok(saved.map(|saved| saved.value))
    }

    fn text(&self, url: &str, limit: u64) -> Result<String> {
        let bytes = (self.get)(url, limit)?;
        String::from_utf8(bytes).map_err(|error| Error::Response {
            url: url.to_owned(),
            message: error.to_string(),
        })
    }
}

/// `None` when there is no file, and also when it is not one this version wrote.
fn read_cache<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error("read", path.to_path_buf(), error)),
    }
}

fn write_cache(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|error| Error::Response {
        url: POPULAR.to_owned(),
        message: error.to_string(),
    })?;
    Ok(write_atomic(path, &bytes)?)
}

/// What GitHub allows as an account name, which is also safe as a file name.
fn is_account(owner: &str) -> bool {
    !owner.is_empty()
        && owner
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

impl Listing {
    /// Tells it from every other skill on skills.sh, and is where its page is.
    #[must_use]
    pub fn id(&self) -> String {
        format!("{}/{}", self.source, self.skill)
    }

    /// Where to fetch it from.
    ///
    /// # Errors
    /// [`ParseError::Website`] for a skill that a website publishes itself.
    pub fn origin(&self) -> Result<Origin, ParseError> {
        if self.source.contains('/') {
            shorthand(&format!("{}@{}", self.source, self.skill))
        } else {
            Err(ParseError::Website(format!(
                "https://skills.sh/site/{}/{}",
                self.source, self.skill
            )))
        }
    }
}

impl fmt::Debug for SkillsSh {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SkillsSh")
            .field("cache_dir", &self.cache_dir)
            .finish()
    }
}

fn parse_search(text: &str) -> Result<Vec<Listing>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let items = value
        .as_array()
        .or_else(|| value.get("skills").and_then(Value::as_array))
        .ok_or("no list of skills")?;
    let mut found = Vec::new();
    for item in items {
        push(&mut found, item);
    }
    Ok(found)
}

fn encode_path(path: &str) -> String {
    path.split('/').map(encode).collect::<Vec<_>>().join("/")
}

fn encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

#[cfg(test)]
#[path = "skills_sh_tests.rs"]
mod tests;
