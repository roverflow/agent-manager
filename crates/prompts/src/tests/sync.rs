use std::fs;

use am_agents::NoPrompt;

use super::{CLAUDE, CODEX, agent, failed, files_under, key, setup};
use crate::{Disk, Error, Prompts, Status, Unreadable};

#[test]
fn starts_with_blocks_to_turn_on_and_writes_nothing() {
    let mut s = setup();
    s.put(CODEX, "mine");
    let mut none = agent("cursor", s.home.path().join("unused"));
    none.prompt = Err(NoPrompt::InSettings);
    s.agents.push(none);
    let state = s.prompts.state(&s.agents).unwrap();

    assert_eq!(state.prompt.base, "");
    assert_eq!(state.prompt.blocks.len(), 3);
    assert!(state.prompt.blocks.iter().all(|block| !block.enabled));
    assert!(state.agents.iter().all(|agent| !agent.enabled));
    assert_eq!(state.agents[2].file, Err(NoPrompt::InSettings));
    assert!(!s.home.path().join("backup").exists());
    assert!(!s.home.path().join("device").exists());
    assert_eq!(s.text(CODEX).unwrap(), "mine");
}

#[test]
fn sync_creates_the_file_and_enables_only_that_agent() {
    let s = setup();
    s.set_base("Be brief.");
    assert_eq!(s.status(CLAUDE), Status::NotSynced);

    let outcome = s.sync(CLAUDE);
    assert_eq!(outcome.synced, [key(CLAUDE)]);
    assert_eq!(s.text(CLAUDE).unwrap(), "Be brief.\n");
    let (enabled, file) = s.state_of(CLAUDE);
    assert_eq!(file.status, Status::Synced);
    assert!(enabled && file.synced_at.is_some());
    assert_eq!(s.text(CODEX), None);
    assert!(!s.enabled(CODEX));
    let stray = files_under(s.home.path());
    assert!(
        stray
            .iter()
            .all(|p| p.extension().is_none_or(|e| e != "tmp"))
    );
}

#[test]
fn a_file_that_was_there_before_is_never_replaced_unasked() {
    let s = setup();
    s.set_base("New");
    s.put(CODEX, "Years of notes\n");
    assert_eq!(s.status(CODEX), Status::External);

    let older = crate::Digest::of(b"something older");
    let normalized = crate::Digest::of(b"Years of notes");
    for replace in [None, Some(older), Some(normalized)] {
        let outcome = s.sync_all(&[s.request(CODEX, replace)]);
        assert_eq!(failed(&outcome), [CODEX]);
        assert!(matches!(outcome.failed[0].error, Error::Changed(_)));
        assert_eq!(s.text(CODEX).unwrap(), "Years of notes\n");
        assert!(!s.enabled(CODEX));
        assert!(s.kept(CODEX).is_empty());
    }

    s.sync_all(&[s.request(CODEX, Some(s.digest(CODEX)))]);
    assert_eq!(s.text(CODEX).unwrap(), "New\n");
    assert_eq!(s.kept(CODEX), ["Years of notes\n"]);
}

#[test]
fn one_refused_agent_does_not_stop_the_others() {
    let s = setup();
    s.set_base("New");
    s.put(CLAUDE, "mine");
    let outcome = s.sync_all(&[CLAUDE, CODEX, "gone"].map(|name| s.request(name, None)));
    assert_eq!(outcome.synced, [key(CODEX)]);
    assert_eq!(failed(&outcome), ["gone", CLAUDE]);
    assert_eq!(s.text(CODEX).unwrap(), "New\n");
}

#[test]
fn a_file_with_the_same_text_is_taken_over_without_a_write() {
    let s = setup();
    s.set_base("One\nTwo");
    s.put(CODEX, "One\r\nTwo\r\n\r\n");
    let outcome = s.sync(CODEX);
    assert_eq!(outcome.synced, [key(CODEX)]);
    assert!(s.kept(CODEX).is_empty());
    assert_eq!(s.text(CODEX).unwrap(), "One\r\nTwo\r\n\r\n");
    assert_eq!(s.status(CODEX), Status::Synced);
}

#[test]
fn an_empty_prompt_is_never_written() {
    let s = setup();
    s.put(CODEX, "mine");
    let outcome = s.sync_all(&[s.request(CODEX, Some(s.digest(CODEX)))]);
    assert!(matches!(outcome.failed[0].error, Error::EmptyPrompt));
    assert_eq!(s.text(CODEX).unwrap(), "mine");
}

#[test]
fn tells_a_changed_prompt_from_a_changed_file() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);

    s.set_base("Two");
    assert_eq!(s.status(CODEX), Status::NotSynced);
    s.sync(CODEX);
    assert_eq!(s.text(CODEX).unwrap(), "Two\n");

    s.put(CODEX, "Two, edited\n");
    assert_eq!(s.status(CODEX), Status::Drifted);
    assert_eq!(failed(&s.sync(CODEX)), [CODEX]);
    assert_eq!(s.text(CODEX).unwrap(), "Two, edited\n");

    fs::remove_file(s.path(CODEX)).unwrap();
    assert_eq!(s.status(CODEX), Status::Drifted);
    assert_eq!(s.sync(CODEX).synced, [key(CODEX)]);
    assert_eq!(s.status(CODEX), Status::Synced);
}

#[test]
fn turning_sync_off_keeps_the_file() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);
    s.prompts.disable(&key(CODEX)).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "One\n");
    assert_eq!(s.status(CODEX), Status::NotSynced);
    assert!(!s.enabled(CODEX));
    s.put(CODEX, "Own way");
    assert_eq!(s.status(CODEX), Status::External);
}

#[test]
fn writing_a_shared_file_for_one_agent_does_not_make_the_other_drifted() {
    let mut s = setup();
    s.agents.push(agent("twin", s.path(CODEX)));
    s.set_base("One");
    let outcome = s.sync_all(&["twin", CODEX].map(|name| s.request(name, None)));
    assert_eq!(outcome.synced.len(), 2);
    s.set_base("Two");
    s.sync(CODEX);
    assert_eq!(s.status("twin"), Status::Synced);
    s.set_base("Three");
    s.sync("twin");
    assert_eq!(s.status(CODEX), Status::Synced);
    assert_eq!(s.state_of(CODEX).1.same_file_as, [key("twin")]);
}

#[test]
fn agents_that_want_different_texts_in_one_file_are_not_both_synced() {
    let mut s = setup();
    s.agents.push(agent("twin", s.path(CODEX)));
    s.set_base("One");
    s.sync_all(&["twin", CODEX].map(|name| s.request(name, None)));
    s.prompts
        .edit(|prompt| {
            let addition = prompt.additions.entry(key("twin")).or_default();
            addition.text = "Twin only".into();
        })
        .unwrap();

    let outcome = s.sync_all(&["twin", CODEX].map(|name| s.request(name, None)));
    assert_eq!(outcome.synced, [key("twin")]);
    assert!(matches!(outcome.failed[0].error, Error::SharedFile { .. }));
    assert_eq!(s.text(CODEX).unwrap(), "One\n\nTwin only\n");
    assert_eq!(s.status("twin"), Status::Synced);
    assert_eq!(s.status(CODEX), Status::NotSynced);
}

#[test]
fn a_file_that_is_not_text_comes_back_byte_for_byte() {
    let s = setup();
    s.set_base("New");
    let bytes = [b'a', 0xff, 0xfe, b'\r', b'\n'];
    s.put(CODEX, bytes);
    let (_, file) = s.state_of(CODEX);
    assert_eq!(file.status, Status::External);
    assert!(matches!(file.disk, Disk::NotText { size: 5, .. }));

    let outcome = s.sync_all(&[s.request(CODEX, Some(s.digest(CODEX)))]);
    assert_eq!(s.text(CODEX).unwrap(), "New\n");
    s.prompts.undo(outcome.undo).unwrap();
    assert_eq!(fs::read(s.path(CODEX)).unwrap(), bytes);
}

#[test]
fn what_cannot_be_read_is_never_written() {
    let s = setup();
    s.set_base("New");
    fs::create_dir_all(s.path(CODEX)).unwrap();
    let huge = usize::try_from(crate::disk::MAX_BYTES).unwrap() + 1;
    s.put(CLAUDE, vec![b'a'; huge]);
    for (name, why) in [
        (CODEX, Unreadable::NotAFile),
        (CLAUDE, Unreadable::TooBig(crate::disk::MAX_BYTES + 1)),
    ] {
        assert_eq!(s.state_of(name).1.disk, Disk::Unreadable(why));
        assert_eq!(s.status(name), Status::External);
        assert_eq!(failed(&s.sync(name)), [name]);
    }
    assert!(s.path(CODEX).is_dir());
    assert_eq!(fs::read(s.path(CLAUDE)).unwrap().len(), huge);
}

#[test]
fn a_damaged_store_is_reported_and_kept() {
    let s = setup();
    let store = s.home.path().join("backup/prompts.json");
    fs::create_dir_all(store.parent().unwrap()).unwrap();
    fs::write(&store, "{ \"base\": \"half").unwrap();
    assert!(s.prompts.state(&s.agents).is_err());
    assert!(s.prompts.edit(|prompt| prompt.base.clear()).is_err());
    let device = s.home.path().join("device");
    assert!(Prompts::open(store.parent().unwrap(), &device).is_err());
    assert_eq!(fs::read_to_string(store).unwrap(), "{ \"base\": \"half");
}

#[test]
fn points_out_overrides_limits_and_files_read_twice() {
    let mut s = setup();
    let home = s.home.path().to_path_buf();
    let shadow = home.join(".codex/AGENTS.override.md");
    s.file_of(CODEX).override_path = Some(shadow.clone());
    s.file_of(CODEX).char_limit = Some(4);
    s.agents
        .push(agent("opencode", home.join("opencode/AGENTS.md")));
    s.file_of("opencode").also_reads = vec![s.path(CLAUDE)];

    s.set_base("One");
    assert!(s.state_of("opencode").1.also_reads.is_empty());
    assert!(!s.state_of(CODEX).1.over_limit);
    s.sync(CLAUDE);
    assert_eq!(s.state_of("opencode").1.also_reads, [key(CLAUDE)]);

    fs::create_dir_all(shadow.parent().unwrap()).unwrap();
    fs::write(&shadow, " \n").unwrap();
    assert_eq!(s.state_of(CODEX).1.overridden_by, None);
    fs::write(&shadow, "wins").unwrap();
    assert_eq!(s.state_of(CODEX).1.overridden_by, Some(shadow));
    s.set_base("Four");
    assert!(s.state_of(CODEX).1.over_limit);
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    use super::*;

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn permissions_survive_a_write_and_snapshots_are_private() {
        let s = setup();
        s.set_base("New");
        s.put(CODEX, "Old");
        set_mode(&s.path(CODEX), 0o640);
        s.sync_all(&[s.request(CODEX, Some(s.digest(CODEX)))]);
        assert_eq!(s.text(CODEX).unwrap(), "New\n");
        assert_eq!(mode(&s.path(CODEX)), 0o640);
        assert_eq!(mode(&s.home.path().join("device/prompt-snapshots")), 0o700);
    }

    #[test]
    fn a_linked_file_is_written_through_the_link() {
        let s = setup();
        s.set_base("New");
        let target = s.home.path().join("dotfiles.md");
        fs::write(&target, "").unwrap();
        fs::create_dir_all(s.path(CODEX).parent().unwrap()).unwrap();
        symlink(&target, s.path(CODEX)).unwrap();
        s.sync(CODEX);
        assert!(fs::symlink_metadata(s.path(CODEX)).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "New\n");

        fs::remove_file(&target).unwrap();
        let disk = s.state_of(CODEX).1.disk;
        assert_eq!(disk, Disk::Unreadable(Unreadable::BrokenLink));
        assert_eq!(failed(&s.sync(CODEX)), [CODEX]);
        assert!(fs::symlink_metadata(s.path(CODEX)).unwrap().is_symlink());
        assert!(!target.exists());
    }

    #[test]
    fn a_link_to_another_agents_file_counts_as_that_file() {
        let s = setup();
        s.set_base("One");
        s.sync(CLAUDE);
        fs::create_dir_all(s.path(CODEX).parent().unwrap()).unwrap();
        symlink(s.path(CLAUDE), s.path(CODEX)).unwrap();
        s.sync(CODEX);
        s.set_base("Two");
        s.sync(CODEX);
        assert_eq!(s.status(CLAUDE), Status::Synced);
        assert_eq!(s.state_of(CLAUDE).1.same_file_as, [key(CODEX)]);
    }

    #[test]
    fn a_read_only_file_is_left_alone() {
        let s = setup();
        s.set_base("One");
        s.sync(CODEX);
        s.set_base("Two");
        set_mode(&s.path(CODEX), 0o444);
        let kept = s.kept(CODEX);
        let outcome = s.sync(CODEX);
        assert!(matches!(outcome.failed[0].error, Error::ReadOnly(_)));
        assert_eq!(s.text(CODEX).unwrap(), "One\n");
        assert_eq!(s.kept(CODEX), kept);
    }

    #[test]
    fn a_write_that_fails_is_no_version_to_go_back_to() {
        let mut s = setup();
        s.agents.push(agent("twin", s.path(CODEX)));
        s.set_base("One");
        s.sync(CODEX);
        s.set_base("Two");
        let kept = s.kept(CODEX);
        let folder = s.path(CODEX).parent().unwrap().to_path_buf();
        set_mode(&folder, 0o555);
        let outcome = s.sync_all(&[CODEX, "twin", CLAUDE].map(|name| s.request(name, None)));
        set_mode(&folder, 0o755);

        assert_eq!(outcome.synced, [key(CLAUDE)]);
        assert_eq!(failed(&outcome), [CODEX, "twin"]);
        assert_eq!(s.text(CODEX).unwrap(), "One\n");
        assert_eq!(s.kept(CODEX), kept);
        assert!(!s.enabled("twin"));
    }
}
