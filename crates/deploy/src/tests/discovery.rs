use super::*;

#[test]
fn discovery_stops_at_skills_and_never_writes_additional_folders() {
    let home = Home::new();
    let extra = home.dir.with_file_name("plugins");
    let nested = home.dir.join("category/nested");
    write(&nested, "---\nname: Found\n---");
    write(&nested.join("embedded"), "not a second skill");
    write(&extra.join("pdf"), "read only");
    link(&home.dir, &home.dir.join("category/cycle")).unwrap();
    let mut reader = agent("a", &home.dir);
    reader.nested = true;
    reader.also_reads.push(extra.clone());
    let agents = [reader];
    let survey = home.deploy.survey(&agents, None).unwrap();
    assert_eq!(survey.folders()[0].entries().count(), 1);
    assert!(
        matches!(survey.folders()[0].get(Path::new("category/nested")),
        Some(State::Foreign { path, manifest, nested: true })
        if path == &nested && manifest.name.as_deref() == Some("Found"))
    );
    assert!(matches!(
        survey.folders()[1].get(Path::new("pdf")),
        Some(State::Foreign { nested: false, .. })
    ));
    let mut add = request(Want::Present, How::Copy);
    add.replace = true;
    home.deploy.apply(plan(&survey, &add)).unwrap();
    assert_eq!(
        fs::read_to_string(extra.join("pdf/SKILL.md")).unwrap(),
        "read only"
    );
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "original"
    );
    assert_eq!(home.survey().folders()[0].entries().count(), 1);
}

#[test]
fn project_deployment_ignores_global_and_unavailable_agents() {
    let home = Home::new();
    let project = home.dir.with_file_name("project");
    let mut a = agent("a", &home.dir);
    a.project_skills_dir = Some(".agent/skills".into());
    let mut b = agent("b", &home.dir);
    b.installed = false;
    b.project_skills_dir = Some("missing".into());
    let mut c = agent("c", &home.dir);
    c.enabled = false;
    c.project_skills_dir = Some("disabled".into());
    let survey = home
        .deploy
        .survey(&[a, b, c, agent("d", &home.dir)], Some(&project))
        .unwrap();
    assert_eq!(survey.folders().len(), 1);
    home.deploy
        .apply(plan(&survey, &request(Want::Present, How::Link)))
        .unwrap();
    assert!(!home.dir.exists());
    assert_eq!(
        fs::read_to_string(project.join(".agent/skills/pdf/SKILL.md")).unwrap(),
        "original"
    );
}

#[test]
fn duplicate_places_cannot_bypass_a_shared_folder_conflict() {
    let home = Home::new();
    home.install(How::Link);
    let agents = [agent("a", &home.dir), agent("b", &home.dir)];
    let survey = home.deploy.survey(&agents, None).unwrap();
    let remove = plan(&survey, &request(Want::Absent, How::Link));
    assert_eq!(survey.folders().len(), 1);
    assert_eq!(
        remove.conflicts()[0].reason,
        Reason::Shared(vec![AgentKey("b".into())])
    );
}

#[test]
fn a_dangling_folder_does_not_hide_a_healthy_agent() {
    let home = Home::new();
    home.install(How::Link);
    let bad = home.dir.with_file_name("dangling");
    link(&home.dir.with_file_name("gone"), &bad).unwrap();
    let agents = [agent("b", &bad), agent("a", &home.dir)];
    let survey = home.deploy.survey(&agents, None).unwrap();
    assert_eq!(survey.folders().len(), 1);
    assert_eq!(
        survey.folders()[0].get(Path::new("pdf")),
        Some(&State::Linked(name("pdf")))
    );
    let mut remove = request(Want::Absent, How::Link);
    remove.agents.push(agents[0].key.clone());
    remove.replace = true;
    remove.shared = true;
    let refused = plan(&survey, &remove);
    assert_eq!(refused.conflicts()[0].path, bad);
    assert_eq!(
        refused.conflicts()[0].reason,
        Reason::Unreadable(vec![agents[0].key.clone()])
    );
    assert!(home.deploy.apply(refused).is_err());
    assert!(home.target().is_symlink());
    remove.agents.pop();
    home.deploy.apply(plan(&survey, &remove)).unwrap();
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
}

#[test]
fn a_bad_entry_in_an_additional_folder_fails_only_its_readers() {
    let home = Home::new();
    let bad = home.dir.with_file_name("plugins");
    fs::create_dir_all(bad.join("unreadable/SKILL.md")).unwrap();
    let mut reader = agent("a", &home.dir);
    reader.also_reads.push(bad.clone());
    let agents = [
        reader,
        agent("b", &bad),
        agent("c", &home.dir.with_file_name("ok")),
    ];
    let survey = home.deploy.survey(&agents, None).unwrap();
    assert_eq!(survey.folders().len(), 2);
    assert_eq!(survey.unreadable().len(), 1);
    assert_eq!(
        survey.unreadable()[0].agents,
        [agents[0].key.clone(), agents[1].key.clone()]
    );
    let mut add = request(Want::Present, How::Link);
    let refused = plan(&survey, &add);
    assert_eq!(refused.conflicts()[0].path, bad);
    assert!(home.deploy.apply(refused).is_err());
    assert!(!home.target().is_symlink());
    add.agents = vec![agents[2].key.clone()];
    home.deploy.apply(plan(&survey, &add)).unwrap();
    assert!(agents[2].skills_dir.join("pdf").is_symlink());
}

#[test]
fn an_unreadable_source_only_hides_the_folders_with_affected_copies() {
    let home = Home::new();
    let agents = [
        agent("a", &home.dir),
        agent("b", &home.dir.with_file_name("shared-source")),
        agent("c", &home.dir.with_file_name("independent")),
    ];
    let mut add = request(Want::Present, How::Copy);
    add.agents.push(agents[1].key.clone());
    let before = home.deploy.survey(&agents, None).unwrap();
    home.deploy.apply(plan(&before, &add)).unwrap();
    let source = home.library.skill_dir(&name("pdf"));
    fs::remove_dir_all(&source).unwrap();
    link(&source, &source).unwrap();

    let survey = home.deploy.survey(&agents, None).unwrap();
    assert_eq!(survey.unreadable().len(), 2);
    assert_eq!(survey.folders().len(), 1);
    assert_eq!(survey.folders()[0].place.agents, [agents[2].key.clone()]);
    assert_eq!(plan(&survey, &add).conflicts().len(), 2);
}

#[test]
fn a_batch_cannot_turn_another_agents_folder_into_a_link() {
    let home = Home::new();
    let agents = [agent("a", &home.dir), agent("b", &home.target())];
    let survey = home.deploy.survey(&agents, None).unwrap();
    let mut add = request(Want::Present, How::Link);
    add.replace = true;
    let proposed = plan(&survey, &add);
    assert!(!proposed.conflicts().is_empty());
    assert!(home.deploy.apply(proposed).is_err());
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
}

#[test]
fn an_edit_shows_in_a_copy_that_was_read_before() {
    let home = Home::new();
    let request = request(Want::Present, How::Copy);
    home.deploy.apply(home.plan(&request)).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = home.target().join("SKILL.md");
    let age = |file: &Path| {
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(old).unwrap();
    };
    let source = home.library.skill_dir(&name("pdf")).join("SKILL.md");
    age(&file);
    age(&source);
    let seen = |edited, outdated| {
        let skill = name("pdf");
        let expected = State::Copied {
            skill,
            edited,
            outdated,
        };
        assert_eq!(
            home.survey().folders()[0].get(Path::new("pdf")),
            Some(&expected)
        );
    };
    seen(false, false);
    seen(false, false);
    fs::write(&file, "Original").unwrap();
    seen(true, false);
    fs::write(&source, "Original").unwrap();
    seen(true, true);
}
