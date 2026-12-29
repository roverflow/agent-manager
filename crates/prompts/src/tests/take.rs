use super::{CLAUDE, CODEX, Setup, key, setup};
use crate::{Addition, Block, Error, Mode, Part, Status, Take, Undo};

fn take(s: &Setup, name: &str, how: Take) -> crate::Result<Undo> {
    s.prompts.take(s.agent(name), how, &s.digest(name))
}

#[test]
fn importing_an_existing_file_makes_it_the_global_prompt() {
    let s = setup();
    s.put(CODEX, "\n# Mine\n");
    take(&s, CODEX, Take::Global).unwrap();
    assert_eq!(s.base(), "# Mine");
    assert_eq!(s.status(CODEX), Status::Synced);

    s.put(CLAUDE, "# Also mine\n");
    take(&s, CLAUDE, Take::Global).unwrap();
    assert_eq!(s.text(CLAUDE).unwrap(), "# Mine\n\n# Also mine\n");
    assert_eq!(s.kept(CLAUDE), ["# Also mine\n"]);
    assert_eq!(s.text(CODEX).unwrap(), "\n# Mine\n");
    assert_eq!(s.status(CODEX), Status::NotSynced);
}

#[test]
fn adding_a_file_to_the_global_prompt_loses_no_text_and_repeats_none() {
    for (base, file, merged) in [
        ("Never use tabs", "Use tabs", "Never use tabs\n\nUse tabs"),
        ("Use tabs always", "Use tabs", "Use tabs always\n\nUse tabs"),
        ("# Me\n\nBe brief.\n", "Be brief.", "# Me\n\nBe brief."),
        (
            "Be brief.",
            "# Me\r\n\r\nBe brief.\r\n- Always",
            "# Me\n\nBe brief.\n- Always",
        ),
    ] {
        let s = setup();
        s.set_base(base);
        s.put(CODEX, file);
        take(&s, CODEX, Take::Global).unwrap();
        assert_eq!(s.base(), merged);
    }
}

#[test]
fn nothing_is_taken_from_a_file_that_was_emptied() {
    let s = setup();
    s.set_base("One");
    s.sync(CODEX);
    s.put(CODEX, "\n");
    assert_eq!(s.status(CODEX), Status::Drifted);
    for how in [Take::Changes, Take::Global, Take::Agent] {
        assert!(matches!(take(&s, CODEX, how), Err(Error::EmptyFile(_))));
    }
    assert_eq!(s.text(CODEX).unwrap(), "\n");
    assert_eq!(s.base(), "One");
}

#[test]
fn a_byte_order_mark_stays_in_its_file() {
    let s = setup();
    s.put(CODEX, "\u{feff}# Mine\n");
    take(&s, CODEX, Take::Global).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "\u{feff}# Mine\n");
    assert_eq!(s.status(CODEX), Status::Synced);
    s.sync(CLAUDE);
    assert_eq!(s.text(CLAUDE).unwrap(), "# Mine\n");
}

#[test]
fn a_file_kept_for_one_agent_does_not_change() {
    let s = setup();
    s.set_base("Global");
    s.put(CODEX, "Codex\r\nonly\r\n");
    take(&s, CODEX, Take::Agent).unwrap();
    assert_eq!(s.text(CODEX).unwrap(), "Codex\r\nonly\r\n");
    assert_eq!(s.status(CODEX), Status::Synced);
    assert_eq!(s.base(), "Global");
    s.set_base("Global 2");
    assert_eq!(s.status(CODEX), Status::Synced);
}

#[test]
fn a_file_that_changed_again_is_not_taken() {
    let s = setup();
    s.put(CODEX, "One");
    let seen = s.digest(CODEX);
    s.put(CODEX, "Two");
    let taken = s.prompts.take(s.agent(CODEX), Take::Global, &seen);
    assert!(matches!(taken, Err(Error::Changed(_))));
    assert_eq!(s.base(), "");
    assert!(!s.enabled(CODEX));
}

fn with_parts() -> Setup {
    let s = setup();
    s.prompts
        .edit(|prompt| {
            prompt.base = "Base".into();
            prompt.blocks = ["a", "b", "off"]
                .map(|id| Block {
                    id: id.into(),
                    name: id.into(),
                    content: format!("## {id}"),
                    enabled: id != "off",
                })
                .into();
            let addition = Addition {
                mode: Mode::Append,
                text: "Codex".into(),
            };
            prompt.additions.insert(key(CODEX), addition);
        })
        .unwrap();
    s.sync(CODEX);
    s
}

#[test]
fn edits_go_back_to_the_part_they_were_made_in() {
    let block = |id: &str| Part::Block(id.into());
    for (edited, part, text) in [
        ("Base 2\n\n## a\n\n## b\n\nCodex\n", Part::Base, "Base 2"),
        (
            "Base\n\n## a\n\nmore\n\n## b\n\nCodex\n",
            block("a"),
            "## a\n\nmore",
        ),
        ("Base\n\n## a\n\n## B!\n\nCodex\n", block("b"), "## B!"),
        (
            "Base\n\n## a\n\n## b\n\nCodex\n- new\n",
            Part::Addition,
            "Codex\n- new",
        ),
        (
            "First\n\nBase\n\n## a\n\n## b\n\nCodex\n",
            Part::Base,
            "First\n\nBase",
        ),
        ("Base\n\n## b\n\nCodex\n", block("a"), ""),
    ] {
        let s = with_parts();
        assert_eq!(s.text(CODEX).unwrap(), "Base\n\n## a\n\n## b\n\nCodex\n");
        s.put(CODEX, edited);
        assert_eq!(s.state_of(CODEX).1.changed_part.as_ref(), Some(&part));

        take(&s, CODEX, Take::Changes).unwrap();
        assert_eq!(s.text(CODEX).unwrap(), edited);
        assert_eq!(s.status(CODEX), Status::Synced);
        let prompt = s.prompts.state(&[]).unwrap().prompt;
        let taken = match &part {
            Part::Base => &prompt.base,
            Part::Addition => &prompt.additions[&key(CODEX)].text,
            Part::Block(id) => &prompt.blocks.iter().find(|b| b.id == *id).unwrap().content,
        };
        assert_eq!(taken, text);
    }
}

#[test]
fn edits_in_two_parts_are_not_guessed_at() {
    let s = with_parts();
    let edited = "Base 2\n\n## a\n\n## b!\n\nCodex\n";
    s.put(CODEX, edited);
    assert_eq!(s.state_of(CODEX).1.changed_part, None);
    assert!(matches!(
        take(&s, CODEX, Take::Changes),
        Err(Error::ManyParts)
    ));
    assert_eq!(s.base(), "Base");
    assert_eq!(s.text(CODEX).unwrap(), edited);
}
