use super::*;

#[test]
#[ignore = "local release timings for 500 skills"]
fn deployment_timings() {
    use std::time::Instant;

    let home = Home::new();
    let mut add = request(Want::Present, How::Link);
    add.skills = (0..500).map(|i| name(&format!("skill-{i}"))).collect();
    for skill in &add.skills {
        write(&home.library.skill_dir(skill), "body");
    }
    let agents = [agent("a", &home.dir)];
    let survey = || home.deploy.survey(&agents, None).unwrap();
    let run = || home.deploy.apply(plan(&survey(), &add)).unwrap();
    let start = Instant::now();
    let first = run();
    let deploy = start.elapsed();
    assert_eq!(first.items.len(), 500);
    assert!(
        first
            .items
            .iter()
            .all(|i| matches!(i.result, Ok(Action::Install(How::Link))))
    );
    let start = Instant::now();
    let found = survey();
    let scan = start.elapsed();
    assert_eq!(found.folders()[0].entries().count(), 500);
    let start = Instant::now();
    let again = run();
    let repeat = start.elapsed();
    assert_eq!(again.items.len(), 500);
    assert!(
        again
            .items
            .iter()
            .all(|i| matches!(i.result, Ok(Action::Keep)))
    );
    eprintln!("deploy {deploy:?}, survey {scan:?}, repeat {repeat:?}");
}

#[test]
#[ignore = "local release timing for a 500 by 20 matrix"]
fn matrix_timings() {
    let home = Home::new();
    let agents: Vec<_> = (0..20)
        .map(|i| agent(&i.to_string(), &home.dir.join(i.to_string())))
        .collect();
    let mut add = request(Want::Present, How::Link);
    add.agents = agents.iter().map(|a| a.key.clone()).collect();
    add.skills = (0..500).map(|i| name(&format!("skill-{i}"))).collect();
    for skill in &add.skills {
        write(&home.library.skill_dir(skill), "body");
    }
    let before = home.deploy.survey(&agents, None).unwrap();
    let report = home.deploy.apply(plan(&before, &add)).unwrap();
    for item in report.items {
        assert_eq!(item.result.unwrap(), Action::Install(How::Link));
    }
    let survey = home.deploy.survey(&agents, None).unwrap();

    let start = std::time::Instant::now();
    let mut linked = 0;
    for folder in survey.folders() {
        for skill in &add.skills {
            if matches!(folder.get(skill.as_ref()), Some(State::Linked(name)) if name == skill) {
                linked += folder.place.agents.len();
            }
        }
    }
    let elapsed = start.elapsed();
    assert_eq!(linked, 10_000);
    eprintln!("500 by 20 matrix {elapsed:?}");
}
