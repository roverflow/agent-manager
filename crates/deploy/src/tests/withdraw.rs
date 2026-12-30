use super::*;
use crate::withdraw;

#[test]
fn withdrawal_uses_link_destinations_even_when_renamed_nested_shared_or_broken() {
    let home = Home::new();
    let source = home.library.skill_dir(&name("pdf"));
    let other = home.library.skill_dir(&name("other"));
    let nested = home.dir.join("category/alias");
    let renamed = home.dir.join("another-name");
    let broken = home.dir.join("stale");
    let unrelated = home.dir.join("unrelated");
    write(&home.target(), "foreign twin");
    link(&source, &renamed).unwrap();
    link(&source, &nested).unwrap();
    link(&home.library.skill_dir(&name("gone")), &broken).unwrap();
    link(&other, &unrelated).unwrap();

    let alias = home.dir.with_file_name("alias");
    link(&home.dir, &alias).unwrap();
    let mut first = agent("a", &alias);
    first.nested = true;
    let unavailable = home.dir.with_file_name("broken-agent");
    link(&home.dir.with_file_name("missing"), &unavailable).unwrap();
    let agents = [first, agent("b", &alias), agent("c", &unavailable)];
    let survey = home.deploy.survey(&agents, None).unwrap();
    assert_eq!(survey.unreadable().len(), 1);
    let remove = withdraw(&survey, &[name("pdf"), name("gone")], true);
    assert!(remove.conflicts().is_empty());
    assert_eq!(remove.steps().len(), 3);
    assert!(
        remove
            .steps()
            .iter()
            .any(|s| s.skill == name("gone") && s.path == broken)
    );
    let report = home.deploy.apply(remove).unwrap();
    for item in report.items {
        assert_eq!(item.result.unwrap(), Action::Remove);
    }
    for path in [renamed, nested, broken] {
        assert_eq!(occupant(&path).unwrap(), Occupant::Absent);
    }
    assert_eq!(pointee(&unrelated), other);
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "foreign twin"
    );
}

#[test]
fn edits_in_a_read_only_folder_block_withdrawal_until_confirmed() {
    let home = Home::new();
    home.install(How::Copy);
    write(&home.target(), "my edits");
    let mut reader = agent("reader", &home.dir.with_file_name("primary"));
    reader.also_reads.push(home.dir.clone());
    let link_path = reader.skills_dir.join("pdf");
    link(&home.library.skill_dir(&name("pdf")), &link_path).unwrap();
    let survey = home.deploy.survey(&[reader], None).unwrap();
    let skills = [name("pdf")];
    let blocked = withdraw(&survey, &skills, false);
    assert_eq!(blocked.conflicts()[0].reason, Reason::Edited);
    assert!(home.deploy.apply(blocked).is_err());
    assert!(link_path.is_symlink());
    assert!(home.target().is_dir());

    let report = home.deploy.apply(withdraw(&survey, &skills, true)).unwrap();
    assert_eq!(occupant(&link_path).unwrap(), Occupant::Absent);
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
    let old = report
        .items
        .iter()
        .find_map(|i| i.trashed.as_ref())
        .unwrap();
    home.library.trash().restore(&old.id).unwrap();
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "my edits"
    );
    assert!(matches!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(State::Foreign { .. })
    ));
}

#[test]
fn a_nested_copy_visible_through_two_places_is_withdrawn_once() {
    let home = Home::new();
    home.install(How::Copy);
    let mut outer = agent("outer", home.dir.parent().unwrap());
    outer.nested = true;
    let survey = home
        .deploy
        .survey(&[outer, agent("a", &home.dir)], None)
        .unwrap();
    let remove = withdraw(&survey, &[name("pdf")], false);
    assert_eq!(remove.steps().len(), 1);
    let report = home.deploy.apply(remove).unwrap();
    assert_eq!(report.items[0].result.as_ref().unwrap(), &Action::Remove);
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
}

#[test]
fn putting_back_restores_links_edits_and_records_but_only_of_the_named_skills() {
    let home = Home::new();
    home.install(How::Copy);
    write(&home.target(), "my edits");
    let source = home.library.skill_dir(&name("pdf"));
    let renamed = home.dir.join("another-name");
    link(&source, &renamed).unwrap();
    write(&home.library.skill_dir(&name("other")), "other");
    let other = home.dir.join("other");
    link(&home.library.skill_dir(&name("other")), &other).unwrap();

    let both = [name("pdf"), name("other")];
    let report = home
        .deploy
        .apply(withdraw(&home.survey(), &both, true))
        .unwrap();
    for item in home
        .deploy
        .put_back(&report.withdrawn(), &both[..1])
        .unwrap()
        .items
    {
        item.result.unwrap();
    }
    assert_eq!(pointee(&renamed), source);
    assert_eq!(occupant(&other).unwrap(), Occupant::Absent);
    assert!(matches!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(State::Copied { edited: true, .. })
    ));

    let again = home
        .deploy
        .put_back(&report.withdrawn(), &both[..1])
        .unwrap();
    assert!(again.items.iter().all(|item| item.result.is_err()));
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "my edits"
    );
}

#[test]
fn an_edit_made_after_the_expected_state_was_read_is_not_replaced() {
    let home = Home::new();
    write(&home.target(), "before");
    let survey = home.survey();
    let mut plan = plan(
        &survey,
        &Request {
            skills: vec![name("pdf")],
            agents: vec![AgentKey("a".into())],
            want: Want::Present,
            how: How::Link,
            replace: true,
            shared: false,
        },
    );
    plan.expect(&home.target(), crate::digest(&home.target()).unwrap());
    write(&home.target(), "edited meanwhile");
    let report = home.deploy.apply(plan).unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Changed(_))));
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "edited meanwhile"
    );
}

#[cfg(windows)]
#[test]
fn a_junction_to_the_library_is_a_link_that_can_be_withdrawn_and_put_back() {
    let home = Home::new();
    let source = home.library.skill_dir(&name("pdf"));
    fs::create_dir(&home.dir).unwrap();
    am_junction::create(&source, &home.target()).unwrap();
    let linked = || {
        let survey = home.survey();
        assert_eq!(
            survey.folders()[0].get(Path::new("pdf")),
            Some(&State::Linked(name("pdf")))
        );
        survey
    };
    let skills = [name("pdf")];
    let report = home
        .deploy
        .apply(withdraw(&linked(), &skills, false))
        .unwrap();
    assert_eq!(report.items[0].result.as_ref().unwrap(), &Action::Remove);
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
    assert_eq!(
        fs::read_to_string(source.join("SKILL.md")).unwrap(),
        "original"
    );

    let back = home.deploy.put_back(&report.withdrawn(), &skills).unwrap();
    assert!(back.items[0].result.is_ok());
    linked();
}
