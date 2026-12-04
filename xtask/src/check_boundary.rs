//! `check-boundary`: the published crates name no contract of the Open Utility
//! Stack; the mapping onto its role contracts lives in the service.

use std::path::{Path, PathBuf};

/// The stack's own names, matched without regard to case.
const STACK: [&str; 2] = ["open-utility-stack", "open utility stack"];

/// The contract names of the vendored profiles (`appointment@1`, …), from their
/// file names, so a new profile is denied without touching this guard.
pub fn contract_names(contracts: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(contracts.join("profiles"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".schema.json").map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

/// Scans every `.rs`, `.md` and `.toml` file below the `crates` for the stack's
/// name and the `contracts`.
pub fn check(crates: &[PathBuf], contracts: &[String]) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for dir in crates {
        crate::collect(
            dir,
            &|p| {
                p.extension()
                    .is_some_and(|x| x == "rs" || x == "md" || x == "toml")
            },
            &mut files,
        );
    }
    if contracts.is_empty() {
        return Err(vec![
            "no contract under schemas/contracts/profiles".to_owned(),
        ]);
    }
    let mut problems = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            let named = STACK
                .iter()
                .copied()
                .find(|s| lower.contains(s))
                .or_else(|| {
                    contracts
                        .iter()
                        .map(String::as_str)
                        .find(|c| line.contains(c))
                });
            if let Some(name) = named {
                problems.push(format!(
                    "{}:{}: names `{name}` of the stack; a published crate names no stack \
                     contract, the service maps onto it",
                    f.display(),
                    n + 1
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "🧱 boundary: {} files of the published crates name no stack contract",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contracts() -> Vec<String> {
        contract_names(&crate::repo_root().join("schemas/contracts"))
    }

    #[test]
    fn the_contracts_are_the_vendored_profiles() {
        let names = contracts();
        assert!(names.iter().any(|n| n == "appointment@1"), "{names:?}");
        assert!(names.iter().any(|n| n == "erasure@1"), "{names:?}");
    }

    #[test]
    fn boundary_guard_fails_on_its_fixture() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/boundary");
        let problems = check(&[dir], &contracts()).unwrap_err();
        for needle in [
            "README.md:3:",
            "bad-manifest.toml:3:",
            "bad.rs:1:",
            "bad.rs:3:",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:#?}"
            );
        }
        assert_eq!(problems.len(), 4, "{problems:#?}");
    }

    #[test]
    fn boundary_guard_passes_the_published_crates() {
        let root = crate::repo_root();
        let result = check(
            &[
                root.join("crates/fieldlink-core"),
                root.join("crates/fieldlink"),
            ],
            &contracts(),
        );
        assert!(result.is_ok(), "{result:#?}");
    }
}
