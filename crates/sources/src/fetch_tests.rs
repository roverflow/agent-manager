use std::fs;

use am_library::{GitSource, SkillName, Source};

use super::*;
use crate::testing::{Server, Traced, files_in, skill, top};
use crate::updates::Update;

#[test]
fn a_named_skill_comes_alone_with_its_source() {
    let server = Server::new();
    server.write(&[
        ("skills/pdf/SKILL.md", &skill("pdf")),
        ("skills/pdf/scripts/run.py", "print()"),
        ("skills/docx/SKILL.md", &skill("docx")),
        ("docs/big.txt", "not a skill"),
    ]);
    let revision = server.commit();
    let traced = Traced::new();

    let fetched = traced
        .fetcher
        .fetch(&server.origin(top(), Some("pdf")), &Cancel::new())
        .unwrap();
    let [pdf] = fetched.skills.as_slice() else {
        panic!("{:?}", fetched.skills);
    };
    assert_eq!(files_in(&pdf.dir), ["SKILL.md", "scripts/run.py"]);
    assert_eq!(pdf.manifest.description.as_deref(), Some("Does pdf"));
    assert_eq!(pdf.name, "pdf");
    let checkout = pdf.dir.parent().unwrap().parent().unwrap().to_path_buf();
    assert_eq!(
        files_in(&checkout),
        ["skills/pdf/SKILL.md", "skills/pdf/scripts/run.py"]
    );
    assert_eq!(
        fetched.source(pdf),
        Source::Git(GitSource {
            url: server.url(),
            subpath: "skills/pdf".to_owned(),
            branch: None,
            revision: revision.clone(),
        })
    );
    if cfg!(unix) {
        assert_eq!(traced.requests(), 2, "folders, files");
    }

    let again = traced
        .fetcher
        .fetch(&server.origin(top(), None), &Cancel::new())
        .unwrap();
    let names: Vec<&str> = again
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(names, ["docx", "pdf"]);
    if cfg!(unix) {
        assert_eq!(traced.requests(), 2, "refs, and the files of docx");
    }
    let dir = again.skills[0].dir.clone();
    drop(again);
    assert!(!dir.exists());
    assert!(pdf.dir.is_dir(), "the first copy stays while it is held");
}

#[test]
fn an_unchanged_repository_costs_one_request() {
    let server = Server::new();
    server.write(&[("SKILL.md", &skill("solo"))]);
    server.commit();
    let traced = Traced::new();
    let origin = server.origin(top(), None);
    let first = traced.fetcher.fetch(&origin, &Cancel::new()).unwrap();
    traced.requests();
    let second = traced.fetcher.fetch(&origin, &Cancel::new()).unwrap();
    if cfg!(unix) {
        assert_eq!(traced.requests(), 1);
    }
    assert_eq!(
        second.skills[0].name,
        server.dir.path().file_name().unwrap().to_string_lossy()
    );
    assert_eq!(second.skills[0].subpath, "");
    assert_ne!(first.skills[0].dir, second.skills[0].dir);
}

#[test]
fn a_tree_url_is_split_at_the_branch_the_remote_has() {
    let server = Server::new();
    server.write(&[("skills/a/SKILL.md", &skill("on main"))]);
    server.commit();
    server.git(&["checkout", "--quiet", "-b", "release/v1"]);
    server.write(&[("skills/a/SKILL.md", &skill("on release/v1"))]);
    server.commit();
    server.git(&["tag", "release/v1/skills", "main"]);
    let traced = Traced::new();
    let fetcher = &traced.fetcher;

    let tree = Within::Tree("release/v1/skills/a".to_owned());
    let fetched = fetcher
        .fetch(&server.origin(tree, None), &Cancel::new())
        .unwrap();
    assert_eq!(
        fetched.skills[0].manifest.name.as_deref(),
        Some("on release/v1")
    );
    let Source::Git(source) = fetched.source(&fetched.skills[0]) else {
        panic!();
    };
    assert_eq!(source.branch.as_deref(), Some("release/v1"));
    assert_eq!(source.subpath, "skills/a");

    let missing = Within::Tree("nope/skills".to_owned());
    let result = fetcher.fetch(&server.origin(missing, None), &Cancel::new());
    assert!(matches!(result, Err(Error::NoRef(name)) if name == "nope"));
    let folder = Within::Tree("main/elsewhere".to_owned());
    let result = fetcher.fetch(&server.origin(folder, None), &Cancel::new());
    assert!(matches!(result, Err(Error::NoPath(path)) if path == "elsewhere"));
}

#[test]
fn a_server_without_filters_and_a_skill_named_only_inside() {
    let server = Server::new();
    server.git(&["config", "uploadpack.allowFilter", "false"]);
    server.write(&[
        ("skills/one/SKILL.md", &skill("Fancy Name")),
        ("skills/two/SKILL.md", &skill("two")),
    ]);
    server.commit();
    let traced = Traced::new();
    let fetcher = &traced.fetcher;
    let fetched = fetcher
        .fetch(&server.origin(top(), Some("Fancy Name")), &Cancel::new())
        .unwrap();
    let subpaths: Vec<&str> = fetched.skills.iter().map(|s| s.subpath.as_str()).collect();
    assert_eq!(subpaths, ["skills/one"]);
    let result = fetcher.fetch(&server.origin(top(), Some("three")), &Cancel::new());
    assert!(matches!(result, Err(Error::NoSkill(name)) if name == "three"));
}

#[cfg(unix)]
#[test]
fn a_skill_with_a_link_out_of_it_is_refused() {
    let server = Server::new();
    server.write(&[
        ("skills/good/SKILL.md", &skill("good")),
        ("skills/bad/SKILL.md", &skill("bad")),
        ("secret.txt", "secret"),
    ]);
    std::os::unix::fs::symlink(
        "../../secret.txt",
        server.dir.path().join("skills/bad/leak"),
    )
    .unwrap();
    server.commit();
    let traced = Traced::new();
    let fetcher = &traced.fetcher;

    let all = fetcher
        .fetch(&server.origin(top(), None), &Cancel::new())
        .unwrap();
    assert_eq!(all.skills.len(), 1);
    assert_eq!(all.skills[0].subpath, "skills/good");
    assert_eq!(
        all.refused,
        [Refused {
            subpath: "skills/bad".to_owned(),
            link: "leak".to_owned()
        }]
    );
    let one = fetcher.fetch(&server.origin(top(), Some("bad")), &Cancel::new());
    assert!(
        matches!(one, Err(Error::EscapingLink { skill, link }) if skill == "skills/bad" && link == "leak")
    );
}

#[test]
fn a_folder_is_used_where_it_is() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("mine/pdf")).unwrap();
    fs::write(root.path().join("mine/pdf/SKILL.md"), skill("pdf")).unwrap();
    let traced = Traced::new();
    let fetcher = &traced.fetcher;
    let fetched = fetcher
        .fetch(&Origin::Folder(root.path().join("mine")), &Cancel::new())
        .unwrap();
    assert_eq!(fetched.skills[0].dir, root.path().join("mine/pdf"));
    assert_eq!(fetched.source(&fetched.skills[0]), Source::Local);
    drop(fetched);
    assert!(root.path().join("mine/pdf/SKILL.md").is_file());

    let cancel = Cancel::new();
    cancel.cancel();
    let result = fetcher.fetch(&Origin::Folder(root.path().join("mine")), &cancel);
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[test]
fn updates_ask_each_repository_once_and_look_at_the_skill_folder() {
    let server = Server::new();
    server.write(&[
        ("skills/a/SKILL.md", &skill("a")),
        ("skills/b/SKILL.md", &skill("b")),
        ("skills/gone/SKILL.md", &skill("gone")),
    ]);
    let first = server.commit();
    let traced = Traced::new();
    let source = |subpath: &str, revision: &str| GitSource {
        url: server.url(),
        subpath: subpath.to_owned(),
        branch: None,
        revision: revision.to_owned(),
    };
    let name = |name: &str| SkillName::new(name).unwrap();
    let many: Vec<(SkillName, GitSource)> = (0..100)
        .map(|n| (name(&format!("a{n}")), source("skills/a", &first)))
        .collect();
    let checked = traced.fetcher.updates(&many, &Cancel::new());
    assert!(
        checked
            .iter()
            .all(|(_, update)| matches!(update, Ok(Update::Current))),
        "{:?}",
        checked[0]
    );
    if cfg!(unix) {
        assert_eq!(traced.requests(), 1);
    }

    server.write(&[("skills/b/SKILL.md", &skill("b2"))]);
    server.git(&["rm", "--quiet", "-r", "skills/gone"]);
    let second = server.commit();
    let skills = [
        (name("a"), source("skills/a", &first)),
        (name("b"), source("skills/b", &first)),
        (name("gone"), source("skills/gone", &first)),
        (name("lost"), source("skills/a", &"1".repeat(40))),
        (name("bad"), source("../x", &first)),
    ];
    let checked = traced.fetcher.updates(&skills, &Cancel::new());
    let names: Vec<&str> = checked.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a", "b", "gone", "lost", "bad"]);
    assert!(matches!(checked[0].1, Ok(Update::Current)), "{checked:?}");
    assert_eq!(
        checked[1].1.as_ref().unwrap(),
        &Update::Available {
            revision: second.clone()
        }
    );
    assert!(matches!(&checked[2].1, Err(Error::NoPath(path)) if path == "skills/gone"));
    assert_eq!(
        checked[3].1.as_ref().unwrap(),
        &Update::Possible { revision: second }
    );
    assert!(matches!(checked[4].1, Err(Error::Origin(_))));
}

#[test]
fn an_annotated_tag_stands_for_its_commit() {
    let server = Server::new();
    server.write(&[("SKILL.md", &skill("tagged"))]);
    let commit = server.commit();
    server.git(&["tag", "--annotate", "v1", "--message", "release"]);
    let traced = Traced::new();
    let at_tag = Within::Ref {
        branch: Some("v1".to_owned()),
        subpath: String::new(),
    };
    let origin = server.origin(at_tag, None);
    traced.fetcher.fetch(&origin, &Cancel::new()).unwrap();
    let fetched = traced.fetcher.fetch(&origin, &Cancel::new()).unwrap();
    assert_eq!(fetched.revision.as_deref(), Some(commit.as_str()));
    let Source::Git(source) = fetched.source(&fetched.skills[0]) else {
        panic!();
    };
    traced.requests();
    let checked = traced.fetcher.updates(
        &[(SkillName::new("tagged").unwrap(), source)],
        &Cancel::new(),
    );
    assert!(matches!(checked[0].1, Ok(Update::Current)), "{checked:?}");
    if cfg!(unix) {
        assert_eq!(traced.requests(), 1);
    }
}

#[test]
fn several_origins_keep_their_order_and_fail_on_their_own() {
    let servers: Vec<Server> = (0..6).map(|_| Server::new()).collect();
    let origins: Vec<Origin> = servers
        .iter()
        .enumerate()
        .map(|(at, server)| {
            let name = format!("skill-{at}");
            if at != 2 {
                server.write(&[(&format!("{name}/SKILL.md"), &skill(&name))]);
            }
            server.commit();
            server.origin(top(), None)
        })
        .collect();
    let traced = Traced::new();
    let fetched = traced.fetcher.fetch_all(&origins, &Cancel::new());
    for (at, fetched) in fetched.into_iter().enumerate() {
        match fetched {
            Ok(fetched) => assert_eq!(fetched.skills[0].name, format!("skill-{at}")),
            Err(error) => assert!(at == 2 && matches!(error, Error::NoSkills), "{error}"),
        }
    }
}

#[test]
fn skills_of_one_repository_are_fetched_together() {
    let server = Server::new();
    let titled = "---\nname: Title\ndescription: d\n---\n";
    server.write(&[
        ("skills/pdf/SKILL.md", &skill("pdf")),
        ("skills/docx/SKILL.md", &skill("docx")),
        ("skills/other/SKILL.md", titled),
    ]);
    server.commit();
    let traced = Traced::new();
    let wanted = ["pdf", "missing", "docx", "Title"];
    let origins = wanted.map(|name| server.origin(top(), Some(name)));
    let fetched = traced.fetcher.fetch_all(&origins, &Cancel::new());
    if cfg!(unix) {
        assert_eq!(traced.requests(), 2, "folders, files");
    }
    let names: Vec<Result<&str, String>> = fetched
        .iter()
        .map(|one| match one {
            Ok(one) => {
                assert_eq!(one.skills.len(), 1);
                Ok(one.skills[0].name.as_str())
            }
            Err(error) => Err(error.to_string()),
        })
        .collect();
    let missing = Err(Error::NoSkill("missing".into()).to_string());
    assert_eq!(names, [Ok("pdf"), missing, Ok("docx"), Ok("other")]);

    let kept = fetched.into_iter().next().unwrap().unwrap();
    assert!(kept.skills[0].dir.join("SKILL.md").exists());
}
