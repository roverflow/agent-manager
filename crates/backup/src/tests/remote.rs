use super::*;

fn seed(p: &Pair) -> std::path::PathBuf {
    let dir = p.root.path().join("publisher");
    git(p.root.path(), &["init", "-b", "main", "publisher"]);
    git(&dir, &["remote", "add", "origin", &p.url()]);
    fs::create_dir(dir.join(".github")).unwrap();
    fs::write(dir.join(".github/x"), "workflow").unwrap();
    fs::write(dir.join("README.md"), "first").unwrap();
    fs::write(dir.join(".gitignore"), "skills/\n").unwrap();
    publish(&dir);
    dir
}

fn publish(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-m", "update repository files"]);
    git(dir, &["push", "origin", "main"]);
}

#[test]
fn remote_files_follow_the_publisher_through_merges_saves_and_restores() {
    let p = Pair::new();
    let publisher = seed(&p);
    let remote = p.root.path().join("remote");
    let workflow = git(&remote, &["rev-parse", "main:.github"]);
    let a = Backup::new(&p.a);
    let b = Backup::new(&p.b);
    add(&p.a, "existing");
    let old = a.save("local history").unwrap().unwrap();
    p.connect();
    let check = |contents: &str| {
        assert_eq!(git(&remote, &["show", "main:README.md"]), contents);
        assert_eq!(git(&remote, &["rev-parse", "main:.github"]), workflow);
        for lib in [&p.a, &p.b] {
            for path in ["README.md", ".github", ".gitignore"] {
                assert!(!lib.backup_dir().join(path).exists(), "{path}");
            }
            assert!(!Backup::new(lib).status().unwrap().uncommitted);
        }
    };
    check("first");
    add(&p.a, "local");
    add(&p.b, "second");
    a.sync().unwrap();
    b.sync().unwrap();
    check("first");
    git(&publisher, &["pull", "--ff-only", "origin", "main"]);
    fs::write(publisher.join("README.md"), "edited").unwrap();
    publish(&publisher);
    for (lib, skill) in [(&p.a, "local"), (&p.b, "second")] {
        change(lib, skill, "new");
        Backup::new(lib).sync().unwrap();
        check("edited");
    }
    a.restore(&old.id).unwrap();
    assert_eq!(
        git(&p.a.backup_dir(), &["show", "HEAD:README.md"]),
        "edited"
    );
    a.sync().unwrap();
    check("edited");
    git(&publisher, &["pull", "--ff-only", "origin", "main"]);
    fs::remove_file(publisher.join("README.md")).unwrap();
    publish(&publisher);
    for (lib, skill) in [(&p.b, "after-delete"), (&p.a, "last")] {
        add(lib, skill);
        Backup::new(lib).sync().unwrap();
        assert!(git(&remote, &["ls-tree", "main", "--", "README.md"]).is_empty());
        assert_eq!(git(&remote, &["rev-parse", "main:.github"]), workflow);
    }
}

#[test]
fn remote_names_cannot_shadow_library_paths() {
    for bad in ["Skills", "LIBRARY.json", "prompts.JSON"] {
        let p = Pair::new();
        let dir = seed(&p);
        fs::write(dir.join(bad), "bad").unwrap();
        publish(&dir);
        let error = Backup::new(&p.a).connect(&p.url()).unwrap_err();
        assert!(
            matches!(error,Error::InvalidTree(ref path) if path==bad),
            "{error}"
        );
    }
}

#[test]
fn repository_only_contents_do_not_replace_a_local_file_or_create_a_commit() {
    let p = Pair::new();
    let publisher = seed(&p);
    let initial = git(&publisher, &["rev-parse", "HEAD"]);
    let a = Backup::new(&p.a);
    let dir = p.a.backup_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("README.md"), "local").unwrap();
    a.connect(&p.url()).unwrap();
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), initial);
    assert!(a.save("nothing changed").unwrap().is_none());
    assert!(!a.status().unwrap().uncommitted);
    assert_eq!(fs::read(dir.join("README.md")).unwrap(), b"local");
    assert!(!dir.join(".github").exists());
    add(&p.a, "first");
    a.sync().unwrap();
    assert_eq!(
        git(&p.root.path().join("remote"), &["show", "main:README.md"]),
        "first"
    );
}
