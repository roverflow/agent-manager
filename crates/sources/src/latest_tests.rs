use am_library::{GitSource, SkillName, Source};

use super::*;
use crate::testing::{Server, Traced, files_in, skill};

#[cfg(unix)]
#[test]
fn many_skills_from_one_repository_cost_what_one_does() {
    let server = Server::new();
    server.write(&[
        ("skills/a/SKILL.md", &skill("a")),
        ("skills/b/SKILL.md", &skill("b")),
        ("skills/c/SKILL.md", &skill("c")),
        ("skills/bad/SKILL.md", &skill("bad")),
        ("secret.txt", "secret"),
    ]);
    std::os::unix::fs::symlink(
        "../../secret.txt",
        server.dir.path().join("skills/bad/leak"),
    )
    .unwrap();
    let first = server.commit();
    server.write(&[
        ("skills/a/new.md", "a2"),
        ("skills/b/new.md", "b2"),
        ("skills/c/new.md", "c2"),
    ]);
    let second = server.commit();
    let installed = |subpath: &str| GitSource {
        url: server.url(),
        subpath: subpath.to_owned(),
        branch: Some("main".to_owned()),
        revision: first.clone(),
    };
    let name = |name: &str| SkillName::new(name).unwrap();

    let alone = Traced::new();
    let one = alone
        .fetcher
        .latest(&[(name("a"), installed("skills/a"))], &Cancel::new());
    assert!(one[0].1.is_ok(), "{one:?}");
    let requests_for_one = alone.requests();

    let together = Traced::new();
    let skills: Vec<(SkillName, GitSource)> = ["a", "b", "bad", "c"]
        .into_iter()
        .map(|skill| (name(skill), installed(&format!("skills/{skill}"))))
        .collect();
    let mut got = together.fetcher.latest(&skills, &Cancel::new());
    assert_eq!(together.requests(), requests_for_one);

    let names: Vec<&str> = got.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a", "b", "bad", "c"]);
    assert!(matches!(
        &got[2].1,
        Err(Error::EscapingLink { skill, link }) if skill == "skills/bad" && link == "leak"
    ));
    let (_, c) = got.pop().unwrap();
    let c = c.unwrap();
    assert_eq!(files_in(&c.dir), ["SKILL.md", "new.md"]);
    assert_eq!(
        c.source,
        Source::Git(GitSource {
            revision: second,
            ..installed("skills/c")
        })
    );
    let a = got.remove(0).1.unwrap();
    drop(got);
    assert!(a.dir.is_dir() && c.dir.is_dir());
    let checkout = c.dir.parent().unwrap().to_path_buf();
    drop((a, c));
    assert!(!checkout.exists());
}
