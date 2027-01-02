use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::origin::{Remote, Within};

const SEARCH_JSON: &str = include_str!("fixtures/search.json");
const POPULAR_HTML: &str = include_str!("fixtures/popular.html");

fn listing(source: &str, skill: &str, installs: u64) -> Listing {
    Listing {
        source: source.to_owned(),
        skill: skill.to_owned(),
        name: skill.to_owned(),
        installs,
        weekly: 0,
        official: false,
        about: None,
    }
}

#[test]
fn reads_a_recorded_search_answer() {
    let found = parse_search(SEARCH_JSON).unwrap();
    assert_eq!(
        found,
        [
            listing("anthropics/skills", "pdf", 258_540),
            listing("anthropics/skills", "docx", 245_742),
            listing("anthropics/skills", "canvas-design", 161_279),
        ]
    );
    assert_eq!(parse_search("[]").unwrap(), []);
    assert!(parse_search("<html>").is_err());
}

#[test]
fn reads_a_recorded_front_page_and_older_layouts() {
    let found = parse_page(POPULAR_HTML);
    assert_eq!(
        found,
        [
            Listing {
                weekly: 87_889,
                official: true,
                ..listing("vercel-labs/skills", "find-skills", 4_926_924)
            },
            Listing {
                weekly: 140_150,
                official: true,
                ..listing("vercel-labs/agent-browser", "agent-browser", 2_268_171)
            },
            Listing {
                weekly: 70_543,
                ..listing("heygen-com/hyperframes", "hyperframes-cli", 2_057_162)
            },
        ]
    );
    let next_data = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":
        {"initialSkills":[{"source":"antfu/skills","skillId":"vite","name":"vite","installs":152}]}}}</script>"#;
    assert_eq!(
        parse_page(next_data),
        [listing("antfu/skills", "vite", 152)]
    );
}

#[test]
fn a_listing_is_fetched_from_its_repository_by_name() {
    let origin = listing("anthropics/skills", "pdf", 1).origin().unwrap();
    assert_eq!(
        origin,
        Origin::Git(Remote {
            url: "https://github.com/anthropics/skills.git".to_owned(),
            within: Within::Ref {
                branch: None,
                subpath: String::new(),
            },
            skill: Some("pdf".to_owned()),
        })
    );
    assert!(matches!(
        listing("example.com", "helper", 1).origin(),
        Err(ParseError::Website(_))
    ));
}

#[test]
fn search_encodes_the_query_and_bounds_the_answer() {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let dir = tempfile::tempdir().unwrap();
    let sh = SkillsSh::with_transport(dir.path().to_path_buf(), move |url, limit| {
        seen.lock().unwrap().push((url.to_owned(), limit));
        Ok(SEARCH_JSON.into())
    });
    assert_eq!(sh.search("pdf & co", 2).unwrap().len(), 2);
    let asked = asked.lock().unwrap();
    assert_eq!(
        asked[0].0,
        "https://skills.sh/api/search?q=pdf%20%26%20co&limit=2"
    );
    assert_eq!(asked[0].1, SEARCH_BYTES);
}

#[test]
fn popular_is_asked_for_once_an_hour() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let dir = tempfile::tempdir().unwrap();
    let sh = SkillsSh::with_transport(dir.path().to_path_buf(), move |_, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(POPULAR_HTML.into())
    });
    assert_eq!(sh.popular().unwrap().len(), 3);
    assert_eq!(sh.popular().unwrap().len(), 3);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let path = dir.path().join("skills-sh-front.json");
    write_cache(&path, &old(Vec::<Listing>::new())).unwrap();
    assert_eq!(sh.popular().unwrap().len(), 3);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

fn old<T>(value: T) -> Cached<T> {
    Cached {
        fetched_at: Timestamp::now().minus(LIST_AGE + Duration::from_secs(60)),
        value,
    }
}

fn offline(cache_dir: &Path) -> SkillsSh {
    SkillsSh::with_transport(cache_dir.to_path_buf(), |url, _| {
        Err(Error::Http {
            url: url.to_owned(),
            message: "offline".to_owned(),
        })
    })
}

#[test]
fn an_old_list_is_shown_when_the_site_cannot_be_reached() {
    let dir = tempfile::tempdir().unwrap();
    let sh = offline(dir.path());
    assert!(matches!(sh.popular(), Err(Error::Http { .. })));
    let list = vec![listing("a/b", "c", 1)];
    let path = dir.path().join("skills-sh-front.json");
    write_cache(&path, &old(list.clone())).unwrap();
    assert_eq!(sh.saved_popular().unwrap(), Some(list.clone()));
    assert_eq!(sh.popular().unwrap(), list);
    assert_eq!(sh.saved_topic(Topic::React).unwrap(), None);
}

#[test]
fn what_is_slow_does_not_hold_back_the_rest_and_nothing_saved_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    let sh = SkillsSh::with_transport(dir.path().to_path_buf(), move |url, _| {
        if url.ends_with("slow") {
            held.lock().unwrap().recv().unwrap();
        }
        Ok(r#"<meta name="description" content="Fine"/>"#.into())
    });
    let first = [listing("a/b", "slow", 1), listing("a/b", "quick", 1)];
    let came = std::sync::Mutex::new(Vec::new());
    sh.about(&first, &|at, _| {
        came.lock().unwrap().push(at);
        if at == 1 {
            let other = [listing("a/b", "meanwhile", 1)];
            sh.about(&other, &|_, _| {}).unwrap();
            release.send(()).unwrap();
        }
    })
    .unwrap();
    assert_eq!(came.into_inner().unwrap(), [1, 0]);
    let path = dir.path().join("skills-sh-about.json");
    let saved: Descriptions = read_cache(&path).unwrap().unwrap();
    assert_eq!(saved.len(), 3);
}

#[test]
fn a_topic_lists_its_skills_with_what_they_do() {
    let page = r#"<script type="application/ld+json">{"@type":"BreadcrumbList"}</script>
        <script type="application/ld+json">{"@type":"CollectionPage","hasPart":[
        {"@type":"SoftwareApplication","name":"shadcn","description":"Use shadcn/ui",
        "url":"https://www.skills.sh/shadcn/ui/shadcn"}]}</script>"#;
    let expected = Listing {
        about: Some("Use shadcn/ui".into()),
        ..listing("shadcn/ui", "shadcn", 0)
    };
    assert_eq!(parse_topic(page), [expected]);
}

#[test]
fn a_page_is_asked_for_once_and_a_failure_again() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let dir = tempfile::tempdir().unwrap();
    let sh = SkillsSh::with_transport(dir.path().to_path_buf(), move |url, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        if url == "https://www.skills.sh/a/b/good" {
            Ok(r#"<meta name="description" content="Don&#x27;t &amp; do"/>"#.into())
        } else if url.ends_with("silent") {
            Ok("<html>".into())
        } else {
            Err(Error::Http {
                url: url.to_owned(),
                message: "offline".to_owned(),
            })
        }
    });
    let all = ["good", "silent", "down"].map(|name| listing("a/b", name, 1));
    let expected = [Some(Some("Don't & do".to_owned())), Some(None), None];
    let ask = || {
        let told = std::sync::Mutex::new(vec![None, None, None]);
        sh.about(&all, &|at, about| told.lock().unwrap()[at] = Some(about))
            .unwrap();
        told.into_inner().unwrap()
    };
    assert_eq!(ask(), expected);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(ask(), expected);
    assert_eq!(calls.load(Ordering::SeqCst), 4);
}

#[test]
fn a_picture_is_saved_and_only_real_accounts_are_asked_for() {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let dir = tempfile::tempdir().unwrap();
    let sh = SkillsSh::with_transport(dir.path().to_path_buf(), move |url, _| {
        seen.lock().unwrap().push(url.to_owned());
        Ok(vec![0x89, b'P'])
    });
    let owners = ["vercel-labs", "../../evil", ""].map(str::to_owned).into();
    for _ in 0..2 {
        let got = std::sync::Mutex::new(Vec::new());
        sh.pictures(&owners, &|owner, picture| {
            got.lock().unwrap().push((owner.to_owned(), picture));
        })
        .unwrap();
        let got = got.into_inner().unwrap();
        assert_eq!(got, [("vercel-labs".to_owned(), vec![0x89, b'P'])]);
    }
    let asked = asked.lock().unwrap();
    assert_eq!(*asked, ["https://github.com/vercel-labs.png?size=64"]);
}
