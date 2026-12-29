//! Reads the pages of skills.sh.

use serde_json::Value;

use crate::skills_sh::Listing;

/// Finds the skills in the front page, wherever the page embeds them: as JSON in its HTML,
/// or inside the JavaScript strings that carry the page's data.
pub(crate) fn parse_page(html: &str) -> Vec<Listing> {
    const MARKER: &str = "__next_f.push([1,";
    let mut found = Vec::new();
    let mut scan = |text: &str| {
        for (at, _) in text.match_indices("{\"source\":") {
            let mut values = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>();
            if let Some(Ok(item)) = values.next() {
                push(&mut found, &item);
            }
        }
    };
    scan(html);
    let mut rest = html;
    while let Some(at) = rest.find(MARKER) {
        rest = &rest[at + MARKER.len()..];
        let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        if let Some(Ok(text)) = strings.next() {
            scan(&text);
        }
    }
    found
}

/// The skills of a topic, from the page's description of itself for search engines.
pub(crate) fn parse_topic(html: &str) -> Vec<Listing> {
    const START: &str = "<script type=\"application/ld+json\">";
    let mut found = Vec::new();
    for script in html.split(START).skip(1) {
        let json = script.split("</script>").next().unwrap_or_default();
        let Ok(value) = serde_json::from_str::<Value>(json) else {
            continue;
        };
        let parts = value.get("hasPart").and_then(Value::as_array);
        found.extend(parts.into_iter().flatten().filter_map(topic_skill));
    }
    found
}

fn topic_skill(part: &Value) -> Option<Listing> {
    let path = part.get("url")?.as_str()?.split("skills.sh/").nth(1)?;
    let (source, skill) = path.rsplit_once('/')?;
    Some(Listing {
        source: source.to_owned(),
        skill: skill.to_owned(),
        name: skill.to_owned(),
        installs: 0,
        weekly: 0,
        official: false,
        about: part
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// The description of the skill that a page is about.
pub(crate) fn parse_about(html: &str) -> Option<String> {
    const START: &str = "<meta name=\"description\" content=\"";
    let text = html.split(START).nth(1)?.split('"').next()?;
    let text = [
        ("&quot;", "\""),
        ("&#x27;", "'"),
        ("&#39;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text.to_owned(), |text, (code, plain)| {
        text.replace(code, plain)
    });
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

pub(crate) fn push(found: &mut Vec<Listing>, item: &Value) {
    let text = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let (Some(source), Some(skill)) = (
        text("source"),
        text("skillId")
            .or_else(|| text("skill_id"))
            .or_else(|| text("id")),
    ) else {
        return;
    };
    if found
        .iter()
        .any(|seen| seen.source == source && seen.skill == skill)
    {
        return;
    }
    found.push(Listing {
        source: source.to_owned(),
        skill: skill.to_owned(),
        name: text("name").unwrap_or(skill).to_owned(),
        installs: item.get("installs").and_then(Value::as_u64).unwrap_or(0),
        weekly: item
            .get("weeklyInstalls")
            .and_then(|weeks| weeks.as_array()?.last()?.as_u64())
            .unwrap_or(0),
        official: item.get("isOfficial") == Some(&Value::Bool(true)),
        about: None,
    });
}
