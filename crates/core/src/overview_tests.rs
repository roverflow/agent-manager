use std::fs;

use am_backup::Connection;
use am_deploy::How;
use am_library::{NewSkill, Source};
use am_prompts::SyncRequest;

use super::{Home, add, deploy, key, name};
use crate::SkillsOverview;

fn skills(home: &Home, agent: &str) -> SkillsOverview {
    let overview = home.app().overview().unwrap();
    overview
        .agents
        .into_iter()
        .find(|found| found.key == key(agent))
        .unwrap()
        .skills
}

#[test]
fn an_agent_counts_only_skills_the_library_lacks() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Link);
    home.write(".claude/skills/mail/SKILL.md", "mail");
    home.write(".claude/skills/notes/SKILL.md", "notes");
    home.write(".cursor/skills/pdf/SKILL.md", "another pdf");

    assert_eq!(home.app().overview().unwrap().names.len(), 1);
    assert_eq!(skills(&home, "claude_code").importable, 2);
    assert_eq!(skills(&home, "cursor").importable, 0);
}

#[test]
fn only_agents_in_use_are_listed() {
    let home = Home::new();
    let app = home.app();
    app.edit_settings(|settings| {
        settings.agents.disabled.insert(key("cursor"));
    })
    .unwrap();
    let agents = app.overview().unwrap().agents;
    assert_eq!(
        agents.iter().map(|agent| &agent.key).collect::<Vec<_>>(),
        [&key("claude_code")]
    );
}

#[test]
fn copies_older_than_the_library_are_counted_for_agents_and_projects() {
    let home = Home::new();
    let app = home.app();
    let project = home.path("work/site");
    fs::create_dir_all(&project).unwrap();
    app.edit_settings(|settings| settings.projects.push(project.clone()))
        .unwrap();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Copy);
    deploy(&app, Some(&project), "pdf", &["claude_code"], How::Copy);
    assert_eq!(skills(&home, "claude_code").outdated, 0);

    home.write("made/pdf/SKILL.md", "newer");
    let newer = NewSkill {
        name: name("pdf"),
        staged: app.library().stage(&home.path("made/pdf")).unwrap(),
        source: Source::Local,
    };
    for result in app.library().replace(vec![newer]).unwrap() {
        result.unwrap();
    }
    assert_eq!(skills(&home, "claude_code").outdated, 1);
    let projects = app.overview().unwrap().projects;
    assert_eq!(projects[0].skills.outdated, 1);
}

#[test]
fn a_project_whose_folder_is_gone_is_unreadable_and_the_rest_still_shows() {
    let home = Home::new();
    let app = home.app();
    let gone = home.path("work/gone");
    app.edit_settings(|settings| settings.projects.push(gone.clone()))
        .unwrap();
    let overview = app.overview().unwrap();
    assert_eq!(overview.projects[0].skills.unreadable, [gone]);
    assert_eq!(overview.agents.len(), 2);
}

#[test]
fn an_instruction_file_edited_after_a_sync_needs_review() {
    let home = Home::new();
    let app = home.app();
    app.prompts()
        .edit(|prompt| prompt.base = "Be brief.".into())
        .unwrap();
    let request = SyncRequest {
        agent: key("claude_code"),
        replace: None,
    };
    let done = app
        .prompts()
        .sync(&app.agents().unwrap(), &[request])
        .unwrap();
    assert!(done.failed.is_empty());
    assert_eq!(app.overview().unwrap().prompts_to_review.unwrap(), 0);

    home.write(".claude/CLAUDE.md", "Be long.");
    assert_eq!(app.overview().unwrap().prompts_to_review.unwrap(), 1);
}

#[test]
fn a_library_that_was_never_synced_says_so() {
    let status = Home::new().app().overview().unwrap().backup.unwrap();
    assert_eq!(status.connection, Connection::NotSetUp);
}

#[test]
fn a_skill_that_several_agents_have_is_counted_once_until_it_is_imported() {
    let home = Home::new();
    home.write(".claude/skills/own/SKILL.md", "own");
    home.write(".cursor/skills/own/SKILL.md", "own");
    let app = home.app();
    assert_eq!(app.overview().unwrap().importable, 1);

    assert_eq!(app.adopt_all().unwrap().skills, [name("own")]);
    let overview = app.overview().unwrap();
    assert_eq!((overview.importable, overview.names.len()), (0, 1));
    assert_eq!(home.read(".cursor/skills/own/SKILL.md"), "own");
}
