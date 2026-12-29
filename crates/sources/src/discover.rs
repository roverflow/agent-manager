use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use am_library::is_skill_dir;
use am_storage::{EntryKind, Tree};

use crate::error::{Result, io_error};

const MANIFESTS: [&str; 2] = ["SKILL.md", "skill.md"];
/// Skills deeper than this many folders are not looked for.
const MAX_DEPTH: usize = 6;
/// Folders of installed packages and tool caches, never of skills to install.
const SKIPPED: [&str; 3] = ["node_modules", ".git", ".hub"];

/// Whether a folder at `path`, relative to where discovery started, may hold skills.
///
/// Hidden folders are passed only on the way to a `skills` folder, which is how agents
/// keep skills in a project (`.claude/skills`, `.agents/skills`, `.codeium/windsurf/skills`),
/// so `.github` and the like are never searched.
fn searched(parts: &[&str]) -> bool {
    if parts.len() > MAX_DEPTH || parts.iter().any(|part| SKIPPED.contains(part)) {
        return false;
    }
    let hidden = parts.iter().position(|part| part.starts_with('.'));
    hidden.is_none_or(|at| parts[at..].contains(&"skills"))
}

/// The skill folders among the paths of a repository's files, relative to where they are
/// listed from. `""` means that folder itself is a skill, and then nothing else is.
/// A skill's own folders are not searched for skills.
pub(crate) fn skill_dirs<'a>(files: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found = BTreeSet::new();
    for file in files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if !MANIFESTS.contains(&name) {
            continue;
        }
        let parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
        if searched(&parts) {
            found.insert(dir.to_owned());
        }
    }
    if found.contains("") {
        return vec![String::new()];
    }
    found
        .iter()
        .filter(|dir| {
            let mut ancestors = dir.match_indices('/').map(|(at, _)| &dir[..at]);
            !ancestors.any(|ancestor| found.contains(ancestor))
        })
        .cloned()
        .collect()
}

/// The same as [`skill_dirs`] for a folder on disk. Links to folders are not followed.
///
/// # Errors
/// When a folder that is searched cannot be listed.
pub(crate) fn skill_dirs_on_disk(root: &Path) -> Result<Vec<String>> {
    if is_skill_dir(root) {
        return Ok(vec![String::new()]);
    }
    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), Vec::<String>::new())];
    while let Some((dir, parts)) = pending.pop() {
        let items = fs::read_dir(&dir).map_err(|e| io_error("list", dir.clone(), e))?;
        for item in items {
            let item = item.map_err(|e| io_error("list", dir.clone(), e))?;
            let kind = item
                .file_type()
                .map_err(|e| io_error("inspect", item.path(), e))?;
            if !kind.is_dir() {
                continue;
            }
            let file_name = item.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if SKIPPED.contains(&name) {
                continue;
            }
            let mut path = parts.clone();
            path.push(name.to_owned());
            let entry_path = item.path();
            if is_skill_dir(&entry_path) {
                let borrowed: Vec<&str> = path.iter().map(String::as_str).collect();
                if searched(&borrowed) {
                    found.push(path.join("/"));
                }
            } else if path.len() < MAX_DEPTH {
                pending.push((entry_path, path));
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// Of the skill folders, the one a user meant by `name`: its folder name, or else the name
/// in its `SKILL.md`. Among equals, the one in plain sight, then the shared `.agents`
/// folder, then other agents' folders, the shallowest first.
pub(crate) fn pick<'a>(dirs: &'a [String], name: &str) -> Option<&'a String> {
    dirs.iter()
        .filter(|dir| dir.rsplit('/').next() == Some(name))
        .min_by_key(|dir| (rank(dir), dir.split('/').count(), *dir))
}

fn rank(dir: &str) -> u8 {
    match dir.split('/').find(|part| part.starts_with('.')) {
        None => 0,
        Some(".agents") => 1,
        Some(_) => 2,
    }
}

/// The first link in a skill's folder that leads out of it, relative to the folder. One with
/// `..` after a name counts too, because the name may be a link that makes `..` lead out.
///
/// # Errors
/// When the folder cannot be listed.
pub(crate) fn escaping_link(dir: &Path) -> Result<Option<String>> {
    let tree = Tree::read(dir)?;
    for entry in &tree.entries {
        let EntryKind::Link(target) = &entry.kind else {
            continue;
        };
        let depth = entry.path.matches('/').count();
        let up = target
            .components()
            .take_while(|part| matches!(part, Component::ParentDir | Component::CurDir))
            .filter(|part| *part == Component::ParentDir)
            .count();
        let plain = target
            .components()
            .skip_while(|part| matches!(part, Component::ParentDir | Component::CurDir))
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        if up > depth || !plain {
            return Ok(Some(entry.path.clone()));
        }
    }
    Ok(None)
}

/// The folder at a `/`-separated path under `root`.
pub(crate) fn join(root: &Path, subpath: &str) -> PathBuf {
    subpath
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_skills_where_agents_and_authors_put_them() {
        let files = [
            "README.md",
            "skills/pdf/SKILL.md",
            "skills/pdf/nested/SKILL.md",
            "skills/pdf/scripts/run.py",
            "skills/group/docx/SKILL.md",
            "skills/group/README.md",
            ".claude/skills/review/SKILL.md",
            ".codeium/windsurf/skills/wind/SKILL.md",
            ".github/workflows/SKILL.md",
            ".hidden/thing/SKILL.md",
            "node_modules/pkg/skill/SKILL.md",
            "legacy/old/skill.md",
            "docs/CLAUDE.md",
            "a/b/c/d/e/f/SKILL.md",
            "x/1/2/3/4/5/6/SKILL.md",
        ];
        assert_eq!(
            skill_dirs(files),
            [
                ".claude/skills/review",
                ".codeium/windsurf/skills/wind",
                "a/b/c/d/e/f",
                "legacy/old",
                "skills/group/docx",
                "skills/pdf",
            ]
        );
        assert_eq!(skill_dirs(["SKILL.md", "skills/x/SKILL.md"]), [""]);
        assert!(skill_dirs(["README.md", "CLAUDE.md"]).is_empty());
    }

    #[test]
    fn a_folder_on_disk_is_searched_by_the_same_rules() {
        let root = tempfile::tempdir().unwrap();
        for dir in [
            "skills/pdf/nested",
            ".github/x",
            "node_modules/y",
            ".agents/skills/z",
        ] {
            fs::create_dir_all(root.path().join(dir)).unwrap();
            fs::write(root.path().join(dir).join("SKILL.md"), "---\n---\n").unwrap();
        }
        fs::write(root.path().join("skills/pdf/SKILL.md"), "").unwrap();
        assert_eq!(
            skill_dirs_on_disk(root.path()).unwrap(),
            [".agents/skills/z", "skills/pdf"]
        );
    }

    #[test]
    fn a_named_skill_prefers_the_plain_copy_over_agent_variants() {
        let dirs: Vec<String> = [
            ".cursor/skills/pdf",
            ".agents/skills/pdf",
            "skills/pdf",
            "pdfs",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(pick(&dirs, "pdf").map(String::as_str), Some("skills/pdf"));
        assert_eq!(
            pick(&dirs[..2], "pdf").map(String::as_str),
            Some(".agents/skills/pdf")
        );
        assert_eq!(pick(&dirs, "pd"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_skill_is_found() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let skill = root.path().join("skill");
        fs::create_dir_all(skill.join("sub")).unwrap();
        symlink("../SKILL.md", skill.join("sub/inside")).unwrap();
        symlink("other", skill.join("dangling-but-inside")).unwrap();
        assert_eq!(escaping_link(&skill).unwrap(), None);
        symlink(".", skill.join("here")).unwrap();
        symlink("here/../secret", skill.join("through")).unwrap();
        assert_eq!(escaping_link(&skill).unwrap(), Some("through".to_owned()));
        fs::remove_file(skill.join("through")).unwrap();
        symlink("../../outside", skill.join("sub/out")).unwrap();
        assert_eq!(escaping_link(&skill).unwrap(), Some("sub/out".to_owned()));
        fs::remove_file(skill.join("sub/out")).unwrap();
        symlink("/etc/passwd", skill.join("abs")).unwrap();
        assert_eq!(escaping_link(&skill).unwrap(), Some("abs".to_owned()));
    }
}
