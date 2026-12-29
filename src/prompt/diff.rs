//! Line-by-line text diff with context folding, used for prompt drift and snapshot comparisons.

const CONTEXT: usize = 3;
const MAX_LCS_CELLS: usize = 250_000;

/// How one line compares between the file on disk and the rendered prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    Same,
    Removed,
    Added,
}

/// One displayed line in a diff hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffLine {
    pub(crate) kind: LineKind,
    pub(crate) old_num: Option<usize>,
    pub(crate) new_num: Option<usize>,
    pub(crate) text: String,
}

/// Either a visible diff line or a collapsed run of unchanged lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row {
    Line(DiffLine),
    Skipped(usize),
}

/// Summary counts of a diff.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DiffStats {
    pub(crate) added: usize,
    pub(crate) removed: usize,
}

/// Computes folded unified diff rows and summary counts from `old` to `new`.
pub(crate) fn unified(old: &str, new: &str) -> (Vec<Row>, DiffStats) {
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let raw = raw_diff(&old_lines, &new_lines);
    let mut stats = DiffStats::default();
    for line in &raw {
        match line.kind {
            LineKind::Added => stats.added += 1,
            LineKind::Removed => stats.removed += 1,
            LineKind::Same => {}
        }
    }
    (fold(raw), stats)
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let normalized = text.strip_suffix('\n').unwrap_or(text);
    normalized
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

fn raw_diff(old: &[&str], new: &[&str]) -> Vec<DiffLine> {
    let prefix = old
        .iter()
        .zip(new.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let old_rem = &old[prefix..];
    let new_rem = &new[prefix..];
    let suffix = old_rem
        .iter()
        .rev()
        .zip(new_rem.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_mid = &old_rem[..old_rem.len() - suffix];
    let new_mid = &new_rem[..new_rem.len() - suffix];

    let mut out = Vec::with_capacity(old.len().max(new.len()));
    for (at, &line) in old[..prefix].iter().enumerate() {
        out.push(DiffLine {
            kind: LineKind::Same,
            old_num: Some(at + 1),
            new_num: Some(at + 1),
            text: line.to_owned(),
        });
    }

    if old_mid.len().saturating_mul(new_mid.len()) <= MAX_LCS_CELLS {
        lcs_diff(old_mid, new_mid, prefix, &mut out);
    } else {
        for (at, &line) in old_mid.iter().enumerate() {
            out.push(DiffLine {
                kind: LineKind::Removed,
                old_num: Some(prefix + at + 1),
                new_num: None,
                text: line.to_owned(),
            });
        }
        for (at, &line) in new_mid.iter().enumerate() {
            out.push(DiffLine {
                kind: LineKind::Added,
                old_num: None,
                new_num: Some(prefix + at + 1),
                text: line.to_owned(),
            });
        }
    }

    let old_tail = old.len() - suffix;
    let new_tail = new.len() - suffix;
    for at in 0..suffix {
        out.push(DiffLine {
            kind: LineKind::Same,
            old_num: Some(old_tail + at + 1),
            new_num: Some(new_tail + at + 1),
            text: old[old_tail + at].to_owned(),
        });
    }
    out
}

fn lcs_diff(old: &[&str], new: &[&str], offset: usize, out: &mut Vec<DiffLine>) {
    let m = old.len();
    let n = new.len();
    let cols = n + 1;
    let mut table = vec![0_u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            let val = if old[i] == new[j] {
                table[(i + 1) * cols + (j + 1)] + 1
            } else {
                table[(i + 1) * cols + j].max(table[i * cols + (j + 1)])
            };
            table[i * cols + j] = val;
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old[i] == new[j] {
            out.push(DiffLine {
                kind: LineKind::Same,
                old_num: Some(offset + i + 1),
                new_num: Some(offset + j + 1),
                text: old[i].to_owned(),
            });
            i += 1;
            j += 1;
        } else if table[(i + 1) * cols + j] >= table[i * cols + (j + 1)] {
            out.push(DiffLine {
                kind: LineKind::Removed,
                old_num: Some(offset + i + 1),
                new_num: None,
                text: old[i].to_owned(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: LineKind::Added,
                old_num: None,
                new_num: Some(offset + j + 1),
                text: new[j].to_owned(),
            });
            j += 1;
        }
    }
    while i < m {
        out.push(DiffLine {
            kind: LineKind::Removed,
            old_num: Some(offset + i + 1),
            new_num: None,
            text: old[i].to_owned(),
        });
        i += 1;
    }
    while j < n {
        out.push(DiffLine {
            kind: LineKind::Added,
            old_num: None,
            new_num: Some(offset + j + 1),
            text: new[j].to_owned(),
        });
        j += 1;
    }
}

fn fold(lines: Vec<DiffLine>) -> Vec<Row> {
    let changed: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| (line.kind != LineKind::Same).then_some(at))
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let len = lines.len();
    let mut keep = vec![false; len];
    for at in changed {
        let start = at.saturating_sub(CONTEXT);
        let end = (at + CONTEXT + 1).min(len);
        for slot in &mut keep[start..end] {
            *slot = true;
        }
    }
    let mut rows = Vec::new();
    let mut skipped = 0_usize;
    for (line, shown) in lines.into_iter().zip(keep) {
        if shown {
            if skipped > 0 {
                rows.push(Row::Skipped(skipped));
                skipped = 0;
            }
            rows.push(Row::Line(line));
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        rows.push(Row::Skipped(skipped));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_texts_produce_no_rows() {
        let (rows, stats) = unified("one\ntwo\n", "one\ntwo\n");
        assert!(rows.is_empty());
        assert_eq!(stats, DiffStats::default());
    }

    #[test]
    fn single_change_keeps_context_and_folds_distant_lines() {
        let old = (1..=20)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let new = old.replace("line 10", "line 10 edited");
        let (rows, stats) = unified(&old, &new);
        assert_eq!(stats.removed, 1);
        assert_eq!(stats.added, 1);
        assert!(matches!(rows.first(), Some(Row::Skipped(6))));
        assert!(matches!(rows.last(), Some(Row::Skipped(7))));
    }

    #[test]
    fn empty_old_marks_every_line_added() {
        let (rows, stats) = unified("", "first\nsecond\n");
        assert_eq!(stats.added, 2);
        assert_eq!(stats.removed, 0);
        assert_eq!(rows.len(), 2);
    }
}
