use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use am_storage::Tree;

use super::{Pair, add, change, git};
use crate::{Backup, Connection, Memory};

/// Makes files look old enough for their times to be trusted, as they are in daily use.
fn settle(dir: &Path) {
    let old = SystemTime::now() - Duration::from_secs(60);
    let age = |dir: &Path| {
        for entry in Tree::read(dir).unwrap().entries {
            let file = File::options().write(true).open(dir.join(entry.path));
            file.unwrap().set_modified(old).unwrap();
        }
    };
    age(dir);
    for part in ["refs", "info"] {
        age(&dir.join(".git").join(part));
    }
    for part in ["HEAD", "index", "config"] {
        let file = File::options()
            .write(true)
            .open(dir.join(".git").join(part));
        file.unwrap().set_modified(old).unwrap();
    }
}

#[test]
fn an_unchanged_library_is_not_asked_about_twice_and_every_change_is_seen() {
    let p = Pair::new();
    let memory = Memory::default();
    let a = Backup::remembering(&p.a, &memory);
    add(&p.a, "one");
    a.connect(&p.url()).unwrap();
    let dir = p.a.backup_dir();
    settle(&dir);
    git(&dir, &["update-index", "--refresh"]);
    settle(&dir);
    let status = a.status().unwrap();
    assert!(!status.uncommitted && matches!(status.connection, Connection::Connected(_)));

    let (objects, away) = (dir.join(".git/objects"), dir.join(".git/away"));
    fs::rename(&objects, &away).unwrap();
    assert!(Backup::new(&p.a).status().is_err(), "git cannot answer now");
    assert_eq!(a.status().unwrap(), status);
    fs::rename(&away, &objects).unwrap();

    change(&p.a, "one", "edited");
    assert!(a.status().unwrap().uncommitted);
    settle(&dir);
    assert!(a.status().unwrap().uncommitted);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "elsewhere"]);
    let status = a.status().unwrap();
    assert_eq!((status.uncommitted, status.ahead), (false, 1));
}

#[test]
fn status_does_not_wait_for_a_sync() {
    let p = Pair::new();
    let memory = Memory::default();
    let a = Backup::remembering(&p.a, &memory);
    add(&p.a, "one");
    a.save("first").unwrap();
    let before = a.status().unwrap();
    let busy = a.lock().unwrap();
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        let a = Backup::remembering(&p.a, &memory);
        scope.spawn(move || send.send(a.status().unwrap()));
        let answer = receive.recv_timeout(Duration::from_secs(10));
        drop(busy);
        assert_eq!(answer.unwrap(), before);
    });
}
