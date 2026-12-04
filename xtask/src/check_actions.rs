//! `check-actions`: every action a workflow uses is pinned to its commit, since a
//! tag or a branch can be moved under a release, with its version beside it.

use std::path::{Path, PathBuf};

/// Scans every `.yml` and `.yaml` file in `dir` for `uses:` lines.
pub fn check(dir: &Path) -> Result<String, Vec<String>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yml" || x == "yaml"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(vec![format!("{}: no workflow", dir.display())]);
    }
    let mut problems = Vec::new();
    let mut actions = 0;
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            problems.push(format!("{}: unreadable", f.display()));
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let Some(rest) = line
                .trim_start()
                .trim_start_matches("- ")
                .strip_prefix("uses:")
            else {
                continue;
            };
            let (target, comment) = rest.split_once('#').unwrap_or((rest, ""));
            let target = target.trim().trim_matches(|c| c == '"' || c == '\'');
            if target.starts_with("./") || target.starts_with("docker://") {
                continue;
            }
            actions += 1;
            let at = format!("{}:{}: `{target}`", f.display(), n + 1);
            let pinned = target
                .rsplit_once('@')
                .is_some_and(|(_, r)| r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit()));
            if !pinned {
                problems.push(format!(
                    "{at} is not pinned to a 40-hex commit; a tag or a branch can move"
                ));
            } else if !is_version(comment.trim()) {
                problems.push(format!(
                    "{at} has no version comment; write `# vX.Y.Z` after the commit"
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "📌 actions: {actions} uses in {} workflows are pinned to a commit",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

/// `v1.2.3`, or a toolchain's `1.94` where the action is tagged by the version it
/// installs.
fn is_version(comment: &str) -> bool {
    let digits = comment.strip_prefix('v').unwrap_or(comment);
    !digits.is_empty()
        && digits
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_guard_fails_on_its_fixture() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/actions");
        let problems = check(&dir).unwrap_err();
        // A tag, a pin without its version, a branch, a reusable workflow on a branch;
        // local, docker, commented and pinned lines pass.
        assert_eq!(problems.len(), 4, "{problems:#?}");
        for (problem, line) in problems.iter().zip(["4", "5", "9", "14"]) {
            assert!(
                problem.contains(&format!("bad.yml:{line}:")),
                "{line}: {problems:#?}"
            );
        }
        assert!(problems[1].contains("no version comment"), "{problems:#?}");
    }

    #[test]
    fn actions_guard_passes_the_workflows() {
        let result = check(&crate::repo_root().join(".github/workflows"));
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn a_version_is_digits_and_dots() {
        assert!(is_version("v5.1.0") && is_version("1.94"));
        assert!(!is_version("") && !is_version("v") && !is_version("main") && !is_version("v5."));
    }
}
