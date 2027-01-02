use std::path::{Path, PathBuf};

use am_core::App;
use am_core::Pick;
use am_core::agents::AgentKey;
use am_core::backup::{Connection, Synced};
use am_core::deploy::{
    Action, Conflict, Error as DeployError, Reason, Report, Request, State, Want, plan,
};
use am_core::library::{Error as LibraryError, SkillName};
use am_core::sources::{Cancel, Origin, Update};
use serde_json::{Value, json};

use crate::Args;
use crate::error::Error;

const SEARCH_RESULTS: usize = 20;

pub(crate) fn run(app: &App, home: &Path, command: &str, args: &Args) -> Result<Value, Error> {
    match command {
        "list" => Ok(list(app)),
        "status" => status(app, args),
        "agents" => agents(app),
        "search" => search(app, args),
        "add" => add(app, home, args),
        "outdated" => outdated(app),
        "update" => update(app, args),
        "adopt" => adopt(app, args),
        "deploy" => deploy(app, args, Want::Present),
        "undeploy" => deploy(app, args, Want::Absent),
        "tag" => tag(app, args, true),
        "untag" => tag(app, args, false),
        "remove" => remove(app, args),
        "backup" => backup(app, args),
        _ => Err(Error::Usage(format!("{command} is not a command"))),
    }
}

fn list(app: &App) -> Value {
    let snapshot = app.library().snapshot();
    let skills = snapshot.skills.iter().map(|skill| {
        let content = skill.content.as_ref();
        json!({
            "name": skill.name,
            "title": content.and_then(|content| content.title.as_ref()),
            "description": content.map(|content| &content.description),
            "files": content.map(|content| content.files),
            "tags": skill.record.tags,
            "source": skill.record.source,
        })
    });
    skills.collect()
}

fn status(app: &App, args: &Args) -> Result<Value, Error> {
    let name = one_skill(args)?;
    if app.library().snapshot().skill(&name).is_none() {
        return Err(app_error(LibraryError::NoSkill(name)));
    }
    let survey = app.survey(args.project.as_deref())?;
    let deployed = survey.folders().iter().flat_map(|folder| {
        let name = &name;
        folder.entries().filter_map(move |(relative, state)| {
            if state.skill() != Some(name) {
                return None;
            }
            let state = match state {
                State::Linked(_) => "linked",
                State::Copied { edited: true, .. } => "edited",
                State::Copied { outdated: true, .. } => "outdated",
                State::Copied { .. } => "copied",
                _ => return None,
            };
            Some(json!({
                "path": folder.place.dir.join(relative),
                "agents": folder.place.agents,
                "state": state,
            }))
        })
    });
    let deployed: Value = deployed.collect();
    let unreadable: Value = survey
        .unreadable()
        .iter()
        .map(|failed| json!({ "path": failed.dir, "error": failed.error.to_string() }))
        .collect();
    Ok(json!({ "name": name, "deployed": deployed, "unreadable": unreadable }))
}

fn agents(app: &App) -> Result<Value, Error> {
    let agents = app.agents()?;
    Ok(agents
        .iter()
        .map(|agent| {
            json!({
                "key": agent.key,
                "name": agent.name,
                "installed": agent.installed,
                "enabled": agent.enabled,
                "badge": agent.badge,
                "skills_dir": agent.skills_dir,
                "prompt": agent.prompt.as_ref().ok().map(|prompt| &prompt.path),
            })
        })
        .collect())
}

fn search(app: &App, args: &Args) -> Result<Value, Error> {
    if args.words.is_empty() {
        return Err(Error::Usage("say what to search for".into()));
    }
    let found = app
        .skills_sh()
        .search(&args.words.join(" "), SEARCH_RESULTS)
        .map_err(app_error)?;
    Ok(found
        .iter()
        .map(|listing| {
            json!({
                "name": listing.name,
                "add": format!("{}@{}", listing.source, listing.skill),
                "installs": listing.installs,
            })
        })
        .collect())
}

fn add(app: &App, home: &Path, args: &Args) -> Result<Value, Error> {
    let Some((origin, wanted)) = args.words.split_first() else {
        return Err(Error::Usage("say where to get skills from".into()));
    };
    let origin = Origin::parse(origin, home)
        .map_err(|error| app_error(am_core::sources::Error::from(error)))?;
    let fetched = app
        .fetcher()
        .fetch(&origin, &Cancel::new())
        .map_err(app_error)?;
    if let Some(missing) = wanted
        .iter()
        .find(|name| !fetched.skills.iter().any(|found| found.name == **name))
    {
        return Err(app_error(am_core::sources::Error::NoSkill(missing.clone())));
    }
    let chosen: Vec<_> = fetched
        .skills
        .iter()
        .filter(|found| wanted.is_empty() || wanted.contains(&found.name))
        .map(|found| {
            Ok((
                found,
                SkillName::from_title(&found.name).map_err(app_error)?,
            ))
        })
        .collect::<Result<_, Error>>()?;
    let picks: Vec<Pick<'_>> = chosen
        .iter()
        .map(|(found, name)| Pick {
            from: &fetched,
            found,
            name,
        })
        .collect();
    let (mut added, mut failed) = (Vec::new(), Vec::new());
    for (name, result) in app.install(&picks)? {
        match result {
            Ok(()) => added.push(name),
            Err(error) => failed.push(format!("{name}: {error}")),
        }
    }
    for refused in &fetched.refused {
        failed.push(format!(
            "{}: the link {} leads out of the skill",
            refused.subpath, refused.link
        ));
    }
    all_done(json!({ "added": added }), failed)
}

fn outdated(app: &App) -> Result<Value, Error> {
    let (mut outdated, mut failed) = (Vec::new(), Vec::new());
    for (name, update) in app.check_updates(&Cancel::new()) {
        match update {
            Ok(Update::Current) => {}
            Ok(Update::Available { revision }) => {
                outdated.push(json!({ "name": name, "revision": revision, "certain": true }));
            }
            Ok(Update::Possible { revision }) => {
                outdated.push(json!({ "name": name, "revision": revision, "certain": false }));
            }
            Err(error) => failed.push(format!("{name}: {error}")),
        }
    }
    all_done(Value::Array(outdated), failed)
}

fn update(app: &App, args: &Args) -> Result<Value, Error> {
    let names = (!args.words.is_empty())
        .then(|| skills(&args.words))
        .transpose()?;
    let updated = app.update(names.as_deref(), &Cancel::new())?;
    let mut failed: Vec<String> = updated
        .failed
        .iter()
        .map(|(name, error)| format!("{name}: {error}"))
        .collect();
    for report in &updated.copies {
        failed.extend(failures(report));
    }
    all_done(
        json!({ "updated": updated.changed, "unchanged": updated.unchanged }),
        failed,
    )
}

fn adopt(app: &App, args: &Args) -> Result<Value, Error> {
    let agents = chosen_agents(app, args)?;
    let survey = app.survey(args.project.as_deref())?;
    let entries: Vec<PathBuf> = survey
        .folders()
        .iter()
        .filter(|folder| {
            folder
                .place
                .writers()
                .iter()
                .any(|key| agents.contains(key))
        })
        .flat_map(|folder| {
            folder
                .entries()
                .filter(|(_, state)| matches!(state, State::Foreign { .. }))
                .map(|(relative, _)| folder.place.dir.join(relative))
        })
        .collect();
    let adopted = app.adopt(&survey, &entries)?;
    let mut failed: Vec<String> = adopted
        .skipped
        .iter()
        .map(|(path, error)| format!("{}: {error}", path.display()))
        .collect();
    for report in &adopted.replaced {
        failed.extend(failures(report));
    }
    all_done(json!({ "adopted": adopted.skills }), failed)
}

fn deploy(app: &App, args: &Args, want: Want) -> Result<Value, Error> {
    let skills = skills(&args.words)?;
    let agents = chosen_agents(app, args)?;
    let survey = app.survey(args.project.as_deref())?;
    let request = Request {
        skills,
        agents,
        want,
        how: app.settings()?.how(),
        replace: args.replace,
        shared: false,
    };
    let report = app
        .deployer()
        .apply(plan(&survey, &request))
        .map_err(app_error)?;
    let changed = report
        .items
        .iter()
        .filter(|item| matches!(item.result, Ok(action) if action != Action::Keep))
        .count();
    all_done(
        json!({ "changed": changed, "unchanged": report.items.len() - changed }),
        failures(&report).collect(),
    )
}

fn tag(app: &App, args: &Args, add: bool) -> Result<Value, Error> {
    let Some((tag, names)) = args.words.split_first() else {
        return Err(Error::Usage("name a tag and some skills".into()));
    };
    let names = skills(names)?;
    let snapshot = app.library().snapshot();
    if let Some(name) = names.iter().find(|name| snapshot.skill(name).is_none()) {
        return Err(app_error(LibraryError::NoSkill(name.clone())));
    }
    app.library()
        .edit(|catalog| {
            for name in &names {
                let tags = &mut catalog.skills.entry(name.clone()).or_default().tags;
                if add {
                    tags.insert(tag.clone());
                } else {
                    tags.remove(tag);
                }
            }
            Ok::<_, LibraryError>(())
        })
        .map_err(app_error)?;
    Ok(json!({ "skills": names }))
}

fn remove(app: &App, args: &Args) -> Result<Value, Error> {
    let names = skills(&args.words)?;
    let removal = app.remove(&names, args.replace).map_err(app_error)?;
    let unread = removal
        .unreadable
        .iter()
        .map(|dir| {
            format!(
                "{} could not be read, so links may be left there",
                dir.display()
            )
        })
        .collect();
    all_done(json!({ "removed": names }), unread)
}

fn backup(app: &App, args: &Args) -> Result<Value, Error> {
    let backup = app.backup();
    let words: Vec<&str> = args.words.iter().map(String::as_str).collect();
    match words[..] {
        [] | ["status"] => {
            let status = backup.status()?;
            let (connected, url) = match status.connection {
                Connection::NotSetUp => ("not set up", None),
                Connection::Local => ("local", None),
                Connection::Connected(url) => ("connected", Some(url)),
            };
            Ok(json!({
                "connection": connected,
                "url": url,
                "uncommitted": status.uncommitted,
                "ahead": status.ahead,
                "behind": status.behind,
                "conflicts": status.conflicts,
            }))
        }
        ["save"] => {
            let version = backup.save("Save library")?;
            Ok(json!({ "saved": version.is_some() }))
        }
        ["sync"] => Ok(synced(&backup.sync()?)),
        ["connect", url] => Ok(synced(&backup.connect(url)?)),
        ["disconnect"] => {
            backup.disconnect()?;
            Ok(json!({ "connection": "local" }))
        }
        _ => Err(Error::Usage(format!(
            "backup {} is not a command",
            words.join(" ")
        ))),
    }
}

fn synced(synced: &Synced) -> Value {
    json!({
        "sent": synced.sent,
        "received": synced.received,
        "conflicts": synced.conflicts,
    })
}

fn one_skill(args: &Args) -> Result<SkillName, Error> {
    match &args.words[..] {
        [name] => SkillName::new(name.as_str()).map_err(app_error),
        _ => Err(Error::Usage("name one skill".into())),
    }
}

fn skills(names: &[String]) -> Result<Vec<SkillName>, Error> {
    if names.is_empty() {
        return Err(Error::Usage("name at least one skill".into()));
    }
    names
        .iter()
        .map(|name| SkillName::new(name.as_str()).map_err(app_error))
        .collect()
}

fn chosen_agents(app: &App, args: &Args) -> Result<Vec<AgentKey>, Error> {
    if args.agents.is_empty() {
        return Err(Error::Usage("name an agent with --agent".into()));
    }
    let known = app.agents()?;
    args.agents
        .iter()
        .map(|key| {
            let agent = known.iter().find(|agent| agent.key.0 == *key);
            match agent {
                Some(agent) if agent.enabled && agent.installed => Ok(agent.key.clone()),
                Some(_) => Err(Error::Usage(format!(
                    "{key} is turned off or not installed"
                ))),
                None => Err(Error::Usage(format!("{key} is not an agent"))),
            }
        })
        .collect()
}

fn failures(report: &Report) -> impl Iterator<Item = String> + '_ {
    report.items.iter().filter_map(|item| {
        let error = item.result.as_ref().err()?;
        Some(format!("{}: {error}", item.path.display()))
    })
}

fn all_done(value: Value, failed: Vec<String>) -> Result<Value, Error> {
    if failed.is_empty() {
        Ok(value)
    } else {
        Err(Error::Partly(value, failed))
    }
}

fn app_error(error: impl Into<am_core::Error>) -> Error {
    match error.into() {
        am_core::Error::Deploy(DeployError::Conflicts(conflicts)) => {
            Error::Partly(Value::Null, conflicts.iter().map(describe).collect())
        }
        error => Error::App(error),
    }
}

fn describe(conflict: &Conflict) -> String {
    let path = conflict.path.display();
    let names = |keys: &[AgentKey]| {
        let keys: Vec<&str> = keys.iter().map(|key| key.0.as_str()).collect();
        keys.join(", ")
    };
    match &conflict.reason {
        Reason::Foreign => format!("{path} did not come from the library"),
        Reason::Edited => format!("{path} was edited"),
        Reason::Folder => format!("{path} holds an agent's whole skills folder"),
        Reason::Unreadable(agents) => format!("{path} cannot be read for {}", names(agents)),
        Reason::Shared(agents) => {
            format!(
                "{path} is also read by {}, which must be named too",
                names(agents)
            )
        }
    }
}
