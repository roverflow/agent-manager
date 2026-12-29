//! Rules from AGENTS.md that neither the compiler nor clippy can check.

const MAX_LINES: usize = 1_000;

/// Problems in one Rust file, each as `path:line: message`.
pub fn source_problems(path: &str, source: &str) -> Vec<String> {
    let mut problems: Vec<String> = source
        .lines()
        .enumerate()
        .filter(|(_, line)| has_plain_comment(line))
        .map(|(i, _)| {
            format!(
                "{path}:{}: only `// SAFETY:` and doc comments are allowed",
                i + 1
            )
        })
        .collect();
    let lines = source.lines().count();
    if lines >= MAX_LINES {
        problems.push(format!(
            "{path}:{lines}: files stay under {MAX_LINES} lines"
        ));
    }
    problems
}

/// Whether every licence choice in an SPDX expression is from the GPL family.
pub fn requires_gpl(licence: &str) -> bool {
    licence.split(" OR ").all(|choice| choice.contains("GPL"))
}

/// A trailing `//` counts only after whitespace and outside a string, so URLs pass.
fn has_plain_comment(line: &str) -> bool {
    let Some(at) = line.match_indices("//").map(|(at, _)| at).find(|&at| {
        let before = &line[..at];
        before.chars().next_back().is_none_or(char::is_whitespace)
            && before
                .replace("\\\"", "")
                .matches('"')
                .count()
                .is_multiple_of(2)
    }) else {
        return false;
    };
    let comment = &line[at..];
    !["///", "//!", "// SAFETY:"]
        .iter()
        .any(|allowed| comment.starts_with(allowed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_plain_comments_but_not_docs_safety_or_urls() {
        let source = concat!(
            "//! module docs\n",
            "/// item docs\n",
            "// SAFETY: checked above\n",
            "let url = \"see // https://example.com\";\n",
            "// leading\n",
            "let x = 1; // trailing\n",
        );
        let lines: Vec<String> = source_problems("a.rs", source)
            .iter()
            .map(|p| p.split(": ").next().unwrap().to_owned())
            .collect();
        assert_eq!(lines, ["a.rs:5", "a.rs:6"]);
    }

    #[test]
    fn flags_files_at_the_line_limit() {
        assert!(source_problems("a.rs", &"x\n".repeat(MAX_LINES - 1)).is_empty());
        assert_eq!(source_problems("a.rs", &"x\n".repeat(MAX_LINES)).len(), 1);
    }

    #[test]
    fn gpl_is_fine_only_as_one_of_several_choices() {
        assert!(requires_gpl("GPL-3.0-or-later"));
        assert!(requires_gpl("LGPL-2.1 OR AGPL-3.0"));
        assert!(!requires_gpl("MIT OR GPL-2.0"));
        assert!(!requires_gpl("MIT AND OFL-1.1"));
    }
}
