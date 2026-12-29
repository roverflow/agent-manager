use std::fs;

use super::{CLAUDE, CODEX, Setup, files_under, key, setup};
use crate::{Error, Status, Take};

#[test]
fn undo_puts_the_file_and_the_sync_back() {
    let s = setup();
    s.set_base("New");
    s.put(CODEX, "Old");
    let outcome = s.sync_all(&[
        s.request(CODEX, Some(s.digest(CODEX))),
        s.request(CLAUDE, None),
    ]);
    s.prompts.undo(outcome.undo).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "Old");
    assert_eq!(s.text(CLAUDE), None);
    assert!(!s.enabled(CODEX) && !s.enabled(CLAUDE));
    assert_eq!(s.status(CODEX), Status::External);
    assert_eq!(s.status(CLAUDE), Status::NotSynced);
}

#[test]
fn undo_of_a_take_leaves_the_edits_drifted() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);
    s.put(CODEX, "One, edited");
    let undo = s
        .prompts
        .take(s.agent(CODEX), Take::Changes, &s.digest(CODEX))
        .unwrap();
    assert_eq!(s.base(), "One, edited");
    s.prompts.undo(undo).unwrap();
    assert_eq!(s.base(), "One");
    assert_eq!(s.status(CODEX), Status::Drifted);
}

#[test]
fn undo_of_a_second_sync_goes_back_to_the_first() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);
    s.set_base("Two");
    let outcome = s.sync(CODEX);
    s.prompts.undo(outcome.undo).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "One\n");
    assert!(s.enabled(CODEX));
    assert_eq!(s.status(CODEX), Status::NotSynced);
}

#[test]
fn undo_refuses_to_take_later_work_with_it() {
    type Later = (&'static str, fn(&Setup));
    let later: [Later; 4] = [
        ("edited", |s| s.put(CODEX, "Two, edited")),
        ("removed", |s| fs::remove_file(s.path(CODEX)).unwrap()),
        ("turned off", |s| s.prompts.disable(&key(CODEX)).unwrap()),
        ("synced again", |s| {
            s.set_base("Three");
            s.sync(CODEX);
        }),
    ];
    for (what, change) in later {
        let s = setup();
        s.set_base("One");
        s.sync(CODEX);
        s.set_base("Two");
        let outcome = s.sync(CODEX);
        change(&s);
        let left = (s.text(CODEX), s.enabled(CODEX));
        let undone = s.prompts.undo(outcome.undo);
        assert!(matches!(undone, Err(Error::ChangedSince)), "{what}");
        assert_eq!((s.text(CODEX), s.enabled(CODEX)), left, "{what}");
    }
}

#[test]
fn undo_of_a_take_does_not_drop_what_was_typed_since() {
    let s = setup();
    s.put(CODEX, "Mine");
    let undo = s
        .prompts
        .take(s.agent(CODEX), Take::Global, &s.digest(CODEX))
        .unwrap();
    s.set_base("Mine, and more");
    assert!(s.prompts.undo(undo).is_err());
    assert_eq!(s.base(), "Mine, and more");
    assert!(s.enabled(CODEX));
}

#[test]
fn undo_leaves_every_file_alone_when_one_has_changed() {
    let s = setup();
    s.set_base("New");
    let outcome = s.sync_all(&[CLAUDE, CODEX].map(|name| s.request(name, None)));
    s.put(CODEX, "New, edited");
    assert!(s.prompts.undo(outcome.undo).is_err());
    assert_eq!(s.text(CLAUDE).unwrap(), "New\n");
    assert_eq!(s.text(CODEX).unwrap(), "New, edited");
    assert_eq!(s.status(CLAUDE), Status::Synced);
}

#[cfg(unix)]
#[test]
fn an_undo_that_fails_halfway_is_taken_back() {
    use std::os::unix::fs::PermissionsExt;
    let s = setup();
    s.set_base("New");
    s.put(CLAUDE, "Old");
    s.put(CODEX, "Old");
    let requests = [CLAUDE, CODEX].map(|name| s.request(name, Some(s.digest(name))));
    let outcome = s.sync_all(&requests);
    fs::set_permissions(s.path(CODEX), fs::Permissions::from_mode(0o444)).unwrap();
    assert!(matches!(
        s.prompts.undo(outcome.undo),
        Err(Error::ReadOnly(_))
    ));
    assert_eq!(s.text(CLAUDE).unwrap(), "New\n");
    assert_eq!(s.status(CLAUDE), Status::Synced);
    assert_eq!(s.status(CODEX), Status::Synced);
}

#[test]
fn restoring_needs_what_was_seen_and_saves_what_it_replaces() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);
    s.put(CODEX, "Two");
    let first = s.prompts.snapshots(&s.path(CODEX)).unwrap().remove(0);
    assert_eq!(first.digest(), None);

    for seen in [None, Some(crate::Digest::of(b"One\n"))] {
        let restored = s.prompts.restore(&first, seen.as_ref());
        assert!(matches!(restored, Err(Error::Changed(_))));
    }
    assert_eq!(s.text(CODEX).unwrap(), "Two");

    let undo = s.prompts.restore(&first, Some(&s.digest(CODEX))).unwrap();
    assert_eq!(s.text(CODEX), None);
    assert_eq!(s.status(CODEX), Status::Drifted);
    assert_eq!(s.kept(CODEX), ["Two", ""]);
    s.prompts.undo(undo).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "Two");
}

#[test]
fn keeps_the_latest_fifty_versions_and_each_content_once() {
    let s = setup();
    s.put(CLAUDE, "shared");
    s.set_base("shared, replaced");
    s.sync_all(&[s.request(CLAUDE, Some(s.digest(CLAUDE)))]);
    s.put(CODEX, "shared");
    let oldest = {
        s.sync_all(&[s.request(CODEX, Some(s.digest(CODEX)))]);
        s.prompts.snapshots(&s.path(CODEX)).unwrap().remove(0)
    };
    for n in 0..51 {
        s.set_base(&format!("version {n}"));
        s.sync(CODEX);
    }

    let kept = s.kept(CODEX);
    assert_eq!(kept.len(), 50);
    assert_eq!(kept[0], "version 49\n");
    assert_eq!(kept[49], "version 0\n");
    let blobs = files_under(&s.home.path().join("device/prompt-snapshots"));
    let blobs = blobs.iter().filter(|p| p.extension().is_none()).count();
    assert_eq!(
        blobs, 51,
        "50 versions and the one the other file still has"
    );
    assert_eq!(s.prompts.read_snapshot(&oldest).unwrap(), "shared");
    assert_eq!(s.kept(CLAUDE), ["shared"]);
}

#[test]
fn undo_of_taking_over_a_file_refuses_after_a_later_sync() {
    let s = setup();
    s.set_base("One");
    s.put(CODEX, "One\n");
    let taken_over = s.sync(CODEX);
    s.set_base("Two");
    s.sync(CODEX);
    let undone = s.prompts.undo(taken_over.undo);
    assert!(matches!(undone, Err(Error::ChangedSince)));
    assert!(s.enabled(CODEX));
    assert_eq!(s.status(CODEX), Status::Synced);
}
