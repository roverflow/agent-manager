use super::*;

fn parse(input: &str) -> Result<Origin, ParseError> {
    Origin::parse(input, Path::new("/nonexistent-home"))
}

fn git(input: &str) -> Remote {
    match parse(input) {
        Ok(Origin::Git(remote)) => remote,
        other => panic!("{input}: {other:?}"),
    }
}

fn whole(url: &str, skill: Option<&str>) -> Remote {
    Remote {
        url: url.to_owned(),
        within: Within::Ref {
            branch: None,
            subpath: String::new(),
        },
        skill: skill.map(str::to_owned),
    }
}

#[test]
fn shorthands_and_web_urls_name_the_same_repository() {
    let repo = "https://github.com/acme/skills.git";
    for input in [
        "acme/skills",
        "acme/skills.git",
        "https://github.com/acme/skills",
        "https://www.github.com/acme/skills/",
        "http://github.com/acme/skills.git",
        "github.com/acme/skills",
        "https://skills.sh/acme/skills",
        "https://github.com/acme/skills?tab=readme#top",
    ] {
        assert_eq!(git(input), whole(repo, None), "{input}");
    }
    for input in [
        "acme/skills/pdf",
        "acme/skills@pdf",
        "https://skills.sh/acme/skills/pdf",
        "www.skills.sh/acme/skills/pdf",
    ] {
        assert_eq!(git(input), whole(repo, Some("pdf")), "{input}");
    }
}

#[test]
fn a_tree_url_keeps_branch_and_folder_together_until_the_refs_are_known() {
    let tree = |input| git(input).within;
    assert_eq!(
        tree("https://github.com/acme/skills/tree/feature/x/skills/pdf"),
        Within::Tree("feature/x/skills/pdf".to_owned())
    );
    assert_eq!(
        tree("https://github.com/acme/skills/blob/main/skills/pdf/SKILL.md"),
        Within::Tree("main/skills/pdf".to_owned())
    );
    assert_eq!(
        tree("https://github.com/acme/skills/tree/main/my%20skills"),
        Within::Tree("main/my skills".to_owned())
    );
    let lab = git("https://gitlab.com/group/sub/repo/-/tree/dev/skills");
    assert_eq!(lab.url, "https://gitlab.com/group/sub/repo.git");
    assert_eq!(lab.within, Within::Tree("dev/skills".to_owned()));
    assert_eq!(
        git("https://gitlab.com/group/sub/repo"),
        whole("https://gitlab.com/group/sub/repo.git", None)
    );
}

#[test]
fn other_git_urls_pass_as_they_are() {
    for url in [
        "git@github.com:acme/private.git",
        "ssh://git@example.com:2222/acme/skills.git",
        "https://git.example.com/acme/skills.git",
        "http://git.example.com/acme/skills",
    ] {
        assert_eq!(git(url), whole(url, None));
    }
}

#[test]
fn dangerous_input_is_refused() {
    let refused = [
        ("-uhack", ParseError::OptionLike("-uhack".to_owned())),
        (
            "ext::sh -c touch% /tmp/x",
            ParseError::Scheme("ext".to_owned()),
        ),
        ("fd::17", ParseError::Scheme("fd".to_owned())),
        (
            "file:///nonexistent/repo",
            ParseError::Scheme("file".to_owned()),
        ),
        (
            "ftp://example.com/repo",
            ParseError::Scheme("ftp".to_owned()),
        ),
        (
            "https://user:secret@github.com/acme/skills",
            ParseError::Credentials,
        ),
        (
            "https://ghp_token@github.com/acme/skills",
            ParseError::Credentials,
        ),
        ("ssh://git:secret@example.com/repo", ParseError::Credentials),
        (
            "https://github.com/acme/skills/tree/main/../../etc",
            ParseError::BadPath("main/../../etc".to_owned()),
        ),
        (
            "acme/skills@../x",
            ParseError::Unrecognised("acme/skills@../x".to_owned()),
        ),
        ("./skills", ParseError::NotAbsolute("./skills".to_owned())),
        (
            "~other/skills",
            ParseError::NotAbsolute("~other/skills".to_owned()),
        ),
        ("", ParseError::Empty),
    ];
    for (input, error) in refused {
        assert_eq!(parse(input), Err(error), "{input}");
    }
    assert!(matches!(
        parse("https://skills.sh/site/example.com/helper"),
        Err(ParseError::Website(_))
    ));
}

#[test]
fn folders_must_exist_and_may_start_at_home() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("skills")).unwrap();
    let parse = |input: &str| Origin::parse(input, home.path());
    let expected = Ok(Origin::Folder(home.path().join("skills")));
    assert_eq!(parse("~/skills"), expected);
    assert_eq!(
        parse(&home.path().join("skills").to_string_lossy()),
        expected
    );
    let url = format!("file://{}", home.path().join("skills").display());
    assert_eq!(parse(&url), expected);
    assert_eq!(
        parse("~/missing"),
        Err(ParseError::NotAFolder(home.path().join("missing")))
    );
}

#[test]
fn a_recorded_source_is_checked_like_typed_input() {
    let source = |url: &str, subpath: &str| GitSource {
        url: url.to_owned(),
        subpath: subpath.to_owned(),
        branch: Some("main".to_owned()),
        revision: "abc".to_owned(),
    };
    assert!(Origin::from_source(&source("https://github.com/a/b.git", "skills/x")).is_ok());
    assert!(Origin::from_source(&source("ext::sh -c x", "")).is_err());
    assert!(Origin::from_source(&source("https://t@github.com/a/b", "")).is_err());
    assert!(Origin::from_source(&source("https://github.com/a/b.git", "../x")).is_err());
}
