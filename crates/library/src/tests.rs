use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::{Error, Library, NewSkill, Preset, SkillName, Source};

fn name(text: &str) -> SkillName {
    SkillName::new(text).unwrap()
}

fn write_skill(dir: &Path, description: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: Title\ndescription: {description}\n---\n"),
    )
    .unwrap();
}

fn new_skill(library: &Library, folder: &Path, as_name: &str, description: &str) -> NewSkill {
    let from = folder.join("incoming");
    write_skill(&from, description);
    NewSkill {
        name: name(as_name),
        staged: library.stage(&from).unwrap(),
        source: Source::Local,
    }
}

fn describe(library: &Library, skill: &str) -> String {
    let snapshot = library.snapshot();
    let content = snapshot.skill(&name(skill)).unwrap().content.clone();
    content.unwrap().description
}

#[test]
fn a_name_that_differs_only_in_case_is_taken_and_does_not_hold_back_others() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(&dir.path().join("root")).unwrap();
    let results = library
        .add(vec![
            new_skill(&library, dir.path(), "pdf", "first"),
            new_skill(&library, dir.path(), "PDF", "second"),
            new_skill(&library, dir.path(), "docx", "third"),
        ])
        .unwrap();
    assert!(matches!(
        results.as_slice(),
        [Ok(_), Err(Error::Exists(_)), Ok(_)]
    ));
    assert_eq!(describe(&library, "pdf"), "first");
    assert_eq!(library.snapshot().skills.len(), 2);
    let staging = library.device_dir().join("staging");
    assert_eq!(fs::read_dir(staging).unwrap().count(), 0);
}

#[test]
fn removing_and_restoring_keeps_tags_presets_and_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let new = ["a", "b", "c"].map(|n| new_skill(&library, dir.path(), n, n));
    library.add(new.into()).unwrap();
    library
        .edit(|catalog| {
            let record = catalog.skills.get_mut(&name("b")).unwrap();
            record.tags.insert("mine".into());
            catalog.presets.push(Preset {
                name: "all".into(),
                skills: ["c", "b", "a"].map(name).into(),
            });
            Ok::<_, Error>(())
        })
        .unwrap();
    let before = library.snapshot();

    let removed = library.remove(&[name("b")]).unwrap();
    assert!(library.snapshot().skill(&name("b")).is_none());
    assert_eq!(library.snapshot().presets[0].skills, ["c", "a"].map(name));

    library.restore(&removed[0]).unwrap();
    assert_eq!(library.snapshot(), before);
}

#[test]
fn replacing_keeps_what_the_user_recorded_and_the_old_files() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    library
        .add(vec![new_skill(&library, dir.path(), "pdf", "old")])
        .unwrap();
    library
        .edit(|catalog| {
            catalog.skills.get_mut(&name("pdf")).unwrap().note = "note".into();
            Ok::<_, Error>(())
        })
        .unwrap();

    let trashed = library
        .replace(vec![new_skill(&library, dir.path(), "pdf", "new")])
        .unwrap()
        .pop()
        .unwrap()
        .unwrap();
    assert_eq!(describe(&library, "pdf"), "new");
    let snapshot = library.snapshot();
    assert_eq!(snapshot.skill(&name("pdf")).unwrap().record.note, "note");

    fs::remove_dir_all(library.skill_dir(&name("pdf"))).unwrap();
    library.trash().restore(&trashed.id).unwrap();
    library.refresh().unwrap();
    assert_eq!(describe(&library, "pdf"), "old");
}

#[test]
fn a_refresh_sees_outside_changes_and_otherwise_returns_the_same_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    library
        .add(vec![new_skill(&library, dir.path(), "pdf", "one")])
        .unwrap();
    let before = library.snapshot();
    assert!(Arc::ptr_eq(&before, &library.refresh().unwrap()));

    write_skill(&library.skill_dir(&name("pdf")), "two");
    write_skill(&library.skill_dir(&name("by-hand")), "three");
    library.refresh().unwrap();
    assert_eq!(describe(&library, "pdf"), "two");
    assert_eq!(describe(&library, "by-hand"), "three");

    fs::remove_dir_all(library.skill_dir(&name("pdf"))).unwrap();
    let after = library.refresh().unwrap();
    assert_eq!(after.skill(&name("pdf")).unwrap().content, None);
}

#[test]
fn a_damaged_index_is_rebuilt_but_a_damaged_catalog_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    library
        .add(vec![new_skill(&library, dir.path(), "pdf", "one")])
        .unwrap();
    fs::write(library.device_dir().join("index.json"), "{").unwrap();
    assert_eq!(
        Library::open(dir.path()).unwrap().snapshot(),
        library.snapshot()
    );

    fs::write(library.backup_dir().join("library.json"), "{").unwrap();
    assert!(matches!(
        Library::open(dir.path()),
        Err(Error::Storage(am_storage::Error::Damaged { .. }))
    ));
}

#[test]
fn an_edit_that_repeats_a_preset_name_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let result = library.edit(|catalog| {
        catalog.presets = vec![Preset::default(), Preset::default()];
        Ok::<_, Error>(())
    });
    assert!(matches!(result, Err(Error::PresetName(_))));
    assert!(library.snapshot().presets.is_empty());
}
