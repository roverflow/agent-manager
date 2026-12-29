use super::*;

#[test]
fn stray_files_and_nested_repositories_never_become_backup_entries() {
    let p = Pair::new();
    add(&p.a, "valid");
    let dir = p.a.backup_dir();
    let skill = p.a.skill_dir(&name("valid"));
    for file in [
        "loose",
        ".DS_Store",
        "Thumbs.db",
        "skills/loose",
        "skills/Thumbs.db",
        "skills/valid/.DS_Store",
        "skills/valid/test.pyc",
    ] {
        fs::write(dir.join(file), "ignored").unwrap();
    }
    git(&skill, &["init", "-b", "main", "nested"]);
    let nested = skill.join("nested");
    fs::write(nested.join("important"), "content").unwrap();
    git(&nested, &["add", "important"]);
    git(&nested, &["commit", "-m", "nested"]);
    p.connect();
    assert_eq!(
        git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]),
        "library.json\nskills/valid/SKILL.md\nskills/valid/nested/important"
    );
    assert_eq!(
        fs::read(p.b.skill_dir(&name("valid")).join("nested/important")).unwrap(),
        b"content"
    );
    fs::write(nested.join("important"), "new").unwrap();
    Backup::new(&p.a).sync().unwrap();
    Backup::new(&p.b).sync().unwrap();
    assert_eq!(
        fs::read(p.b.skill_dir(&name("valid")).join("nested/important")).unwrap(),
        b"new"
    );
    assert!(!Backup::new(&p.a).status().unwrap().uncommitted);
}

#[cfg(unix)]
#[test]
fn internal_links_round_trip() {
    let p = Pair::new();
    add(&p.a, "links");
    let dir = p.a.skill_dir(&name("links"));
    fs::create_dir(dir.join("sub")).unwrap();
    std::os::unix::fs::symlink("../SKILL.md", dir.join("sub/ref")).unwrap();
    p.connect();
    let link = p.b.skill_dir(&name("links")).join("sub/ref");
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("../SKILL.md"));
    assert_eq!(fs::read(&link).unwrap(), b"links");
}

#[cfg(unix)]
#[test]
fn rejects_escaping_links_before_any_replacement() {
    use std::os::unix::fs::symlink;
    let p = Pair::new();
    add(&p.a, "inbox");
    add(&p.a, "unrelated");
    p.connect();
    change(&p.a, "unrelated", "incoming");
    let dir = p.a.backup_dir();
    let attack = |path: &str, target: &str| {
        symlink(target, dir.join(path)).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-m", "invalid link"]);
        git(&dir, &["push", "origin", "HEAD:main"]);
        let error = Backup::new(&p.b).sync().unwrap_err().to_string();
        assert!(error.contains(path), "{error}");
        assert_eq!(read(&p.b, "unrelated"), "unrelated");
        fs::remove_file(dir.join(path)).unwrap();
    };
    attack("skills/inbox/link", "../unrelated/SKILL.md");
    attack("skills/inbox/link", "/outside");
    attack("bad", "skills/inbox");
    attack("skills/bad", "inbox");
    if cfg!(target_os = "linux") {
        fs::create_dir(dir.join("skills/inbox/x")).unwrap();
        fs::write(dir.join("skills/inbox/x/file"), "value").unwrap();
        attack("skills/inbox/X", ".");
    }
}

#[cfg(unix)]
#[test]
fn a_local_link_cannot_publish_an_escape_through_another_link() {
    use std::os::unix::fs::symlink;
    let p = Pair::new();
    add(&p.a, "safe");
    p.connect();
    let dir = p.a.skill_dir(&name("safe"));
    symlink(".", dir.join("here")).unwrap();
    symlink("here/../outside", dir.join("escape")).unwrap();
    let error = Backup::new(&p.a).sync().unwrap_err().to_string();
    assert!(error.contains("skills/safe/escape"), "{error}");
    assert!(Backup::new(&p.b).sync().unwrap().received.is_empty());
}

#[cfg(unix)]
#[test]
fn a_manifest_link_to_a_directory_cannot_break_the_library() {
    let p = Pair::new();
    add(&p.a, "original");
    p.connect();
    let dir = p.a.backup_dir();
    change(&p.a, "original", "must not apply");
    fs::create_dir(dir.join("skills/broken")).unwrap();
    std::os::unix::fs::symlink(".", dir.join("skills/broken/SKILL.md")).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "invalid manifest"]);
    git(&dir, &["push", "origin", "HEAD:main"]);
    let error = Backup::new(&p.b).sync().unwrap_err().to_string();
    assert!(error.contains("broken"), "{error}");
    let reopened = Library::open(&p.root.path().join("b")).unwrap();
    assert_eq!(read(&reopened, "original"), "original");
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_skill_cannot_publish_a_deletion() {
    let p = Pair::new();
    add(&p.a, "linked");
    p.connect();
    let skill = p.a.skill_dir(&name("linked"));
    let outside = p.root.path().join("outside");
    fs::rename(&skill, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &skill).unwrap();
    let result = Backup::new(&p.a).sync();
    assert!(matches!(result, Err(Error::InvalidTree(_))), "{result:?}");
    Backup::new(&p.b).sync().unwrap();
    assert_eq!(read(&p.b, "linked"), "linked");
}

#[test]
fn skill_gitignore_cannot_hide_files_from_backup() {
    let p = Pair::new();
    add(&p.a, "skill");
    let dir = p.a.skill_dir(&name("skill"));
    fs::write(dir.join(".gitignore"), "private\n").unwrap();
    let a = Backup::new(&p.a);
    a.save("base").unwrap();
    fs::write(dir.join("private"), "needed").unwrap();
    assert!(a.status().unwrap().uncommitted);
    let content = [
        "draft.lock",
        "Cargo.lock",
        "uv.lock",
        "yarn.lock",
        ".foo.tmp",
    ];
    for file in content {
        fs::write(dir.join(file), file).unwrap();
    }
    fs::write(
        p.a.backup_dir().join(".library.json.abc-1-2.tmp"),
        "temporary",
    )
    .unwrap();
    p.connect();
    let restored = p.b.skill_dir(&name("skill"));
    assert_eq!(fs::read(restored.join("private")).unwrap(), b"needed");
    for file in content {
        assert_eq!(fs::read_to_string(restored.join(file)).unwrap(), file);
    }
    assert!(!p.b.backup_dir().join(".library.json.abc-1-2.tmp").exists());
    change(&p.b, "skill", "replacement");
    Backup::new(&p.b).sync().unwrap();
    Backup::new(&p.a).sync().unwrap();
    assert_eq!(fs::read(dir.join("Cargo.lock")).unwrap(), b"Cargo.lock");
}

#[test]
fn sync_500_skills() {
    use std::time::Instant;
    let p = Pair::new();
    let source = tempdir().unwrap();
    fs::write(source.path().join("SKILL.md"), "first").unwrap();
    let batch = (0..500)
        .map(|i| NewSkill {
            name: name(&format!("item-{i}")),
            staged: p.a.stage(source.path()).unwrap(),
            source: Source::Local,
        })
        .collect();
    p.a.add(batch)
        .unwrap()
        .into_iter()
        .collect::<am_library::Result<Vec<_>>>()
        .unwrap();
    p.connect();
    let a = Backup::new(&p.a);
    let b = Backup::new(&p.b);
    assert_eq!(p.b.snapshot().skills.len(), 500);
    let mut idle = Vec::new();
    let mut upload = Vec::new();
    let mut download = Vec::new();
    for n in 0..7 {
        let start = Instant::now();
        let unchanged = a.sync().unwrap();
        idle.push(start.elapsed());
        assert_eq!(unchanged, super::super::Synced::default());
        let item = format!("item-{n}");
        change(&p.a, &item, "changed");
        let start = Instant::now();
        let sent = a.sync().unwrap();
        upload.push(start.elapsed());
        assert_eq!(sent.sent, [name(&item)]);
        let start = Instant::now();
        let received = b.sync().unwrap();
        download.push(start.elapsed());
        assert_eq!(received.received, [name(&item)]);
        assert_eq!(read(&p.b, &item), "changed");
    }
    for (label, mut samples) in [("idle", idle), ("upload", upload), ("download", download)] {
        samples.sort_unstable();
        eprintln!("{label} median {:?}, samples {samples:?}", samples[3]);
    }
}
