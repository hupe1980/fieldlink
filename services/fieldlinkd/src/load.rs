//! Reading the catalogue and the data directory at start. Any fault stops the start,
//! and every fault is named.

use std::fmt;
use std::fs;
use std::path::Path;

use fieldlink_core::limits::{MAX_FILE_BYTES, MAX_FILES};
use fieldlink_core::{Catalog, Directory, SourceFile, compile, golden, party};

use crate::work_orders;

/// Why the service cannot start with these directories: one line per fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError(pub Vec<String>);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("\n"))
    }
}

impl std::error::Error for LoadError {}

/// What the service holds in memory from start to stop.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The compiled catalogue.
    pub catalog: Catalog,
    /// The files the catalogue decides with, as they are stored under its version.
    pub catalog_sources: Vec<SourceFile>,
    /// The Auftraggeber, the firms and the frameworks.
    pub directory: Directory,
    /// Which job type a requested line becomes; `None` where none may be requested.
    pub work_requests: Option<work_orders::Mapping>,
}

/// The files a catalogue's version is over: its header and its job types. Golden
/// tests decide nothing and are not part of a version.
pub fn deciding(files: &[SourceFile]) -> Vec<SourceFile> {
    files
        .iter()
        .filter(|file| file.path == "catalog.toml" || file.path.starts_with("jobs/"))
        .cloned()
        .collect()
}

fn is_toml(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
}

/// The `.toml` files below `dir`, two levels deep, with paths relative to it.
/// Reading stops one file past the limit, which the compiler then names.
fn files(dir: &Path, faults: &mut Vec<String>) -> Vec<SourceFile> {
    let mut out = Vec::new();
    let mut walk = |inner: &Path, prefix: &str, out: &mut Vec<SourceFile>| -> Vec<String> {
        let Ok(entries) = fs::read_dir(inner) else {
            faults.push(format!(
                "{}: Das Verzeichnis ist nicht lesbar.",
                inner.display()
            ));
            return Vec::new();
        };
        let mut below = Vec::new();
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        for name in names {
            let path = inner.join(&name);
            let relative = format!("{prefix}{name}");
            if path.is_dir() {
                below.push(name);
            } else if is_toml(&path) && out.len() <= MAX_FILES {
                let small =
                    fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_FILE_BYTES as u64);
                // An oversized file is handed on empty-handed: the compiler names the limit.
                let text = if small {
                    fs::read_to_string(&path)
                } else {
                    Ok("x".repeat(MAX_FILE_BYTES + 1))
                };
                match text {
                    Ok(text) => out.push(SourceFile {
                        path: relative,
                        text,
                    }),
                    Err(_) => faults.push(format!("{relative}: Die Datei ist kein lesbarer Text.")),
                }
            }
        }
        below
    };
    for sub in walk(dir, "", &mut out) {
        walk(&dir.join(&sub), &format!("{sub}/"), &mut out);
    }
    out
}

/// Compiles the catalogue directory and the data directory, runs the catalogue's
/// golden tests, and returns both or every fault of both.
pub fn load(catalog_dir: &Path, data_dir: &Path) -> Result<Loaded, LoadError> {
    let mut faults = Vec::new();
    let catalog_files = files(catalog_dir, &mut faults);
    let mut data_files = files(data_dir, &mut faults);
    let requests = data_files
        .iter()
        .position(|file| file.path == work_orders::FILE)
        .map(|at| data_files.remove(at));
    if let Err(reasons) = work_orders::sites(data_dir) {
        faults.extend(reasons);
    }
    if let Err(reason) = crate::site_authority::read(data_dir) {
        faults.push(reason);
    }
    let catalog = match compile(&catalog_files) {
        Ok(catalog) => Some(catalog),
        Err(errors) => {
            let dir = catalog_dir.display();
            faults.extend(
                errors
                    .iter()
                    .map(|error| format!("{dir}/{error} [{}]", error.code.as_str())),
            );
            None
        }
    };
    let Some(catalog) = catalog else {
        return Err(LoadError(faults));
    };
    if let Err(failures) = golden::run(&catalog) {
        let dir = catalog_dir.display();
        faults.push(format!(
            "{dir}: {} Tests des Katalogs schlagen fehl; `fieldlink catalog check` zeigt sie.",
            failures.len()
        ));
    }
    let work_requests = requests.and_then(|file| {
        work_orders::compile(&file.text, &catalog)
            .map_err(|found| faults.extend(found))
            .ok()
    });
    match party::compile(&catalog, &data_files) {
        Ok(directory) if faults.is_empty() => Ok(Loaded {
            catalog,
            catalog_sources: deciding(&catalog_files),
            directory,
            work_requests,
        }),
        Ok(_) => Err(LoadError(faults)),
        Err(errors) => {
            let dir = data_dir.display();
            faults.extend(
                errors
                    .iter()
                    .map(|error| format!("{dir}/{error} [{}]", error.code.as_str())),
            );
            Err(LoadError(faults))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// A copy of the sample data directory with the firm's file changed.
    fn data_dir(name: &str, change: impl Fn(&str) -> String) -> std::path::PathBuf {
        let from = repo().join("examples/musterstadt");
        let dir =
            std::env::temp_dir().join(format!("fieldlink-load-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in ["firms", "frameworks"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for file in [
            "auftraggeber.toml",
            "firms/elektro-meier.toml",
            "frameworks/elektro-meier.toml",
        ] {
            let text = fs::read_to_string(from.join(file)).unwrap();
            let text = if file.starts_with("firms/") {
                change(&text)
            } else {
                text
            };
            fs::write(dir.join(file), text).unwrap();
        }
        dir
    }

    #[test]
    fn the_sample_loads_with_the_sources_its_version_is_over() {
        let loaded = load(
            &repo().join("catalog/example-msb"),
            &repo().join("examples/musterstadt"),
        )
        .unwrap();
        let paths: Vec<&str> = loaded
            .catalog_sources
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(paths, ["catalog.toml", "jobs/zaehlerwechsel.toml"]);
        // Compiled alone they give the version the service runs with.
        let again = compile(&loaded.catalog_sources).unwrap();
        assert_eq!(again.version(), loaded.catalog.version());
        let people: Vec<&str> = loaded.directory.firms[0]
            .people
            .iter()
            .map(|person| person.id.as_str())
            .collect();
        assert_eq!(people, ["kemal-aydin", "jonas-keller", "lea-brandt"]);
    }

    #[test]
    fn a_person_without_an_id_stops_the_start_and_is_named() {
        let catalog = repo().join("catalog/example-msb");
        let missing = data_dir("missing", |text| {
            text.replace("id   = \"jonas-keller\"\n", "")
        });
        let LoadError(faults) = load(&catalog, &missing).unwrap_err();
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(
            faults[0].contains("firms/elektro-meier.toml:27:1")
                && faults[0].contains("\u{201A}id\u{2018} fehlt")
                && faults[0].ends_with("[missing-key]"),
            "{faults:?}"
        );
        let twice = data_dir("twice", |text| text.replace("jonas-keller", "lea-brandt"));
        let LoadError(faults) = load(&catalog, &twice).unwrap_err();
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(faults[0].ends_with("[duplicate-id]"), "{faults:?}");
        for dir in [missing, twice] {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
