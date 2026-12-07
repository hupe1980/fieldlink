//! The command examples of the docs pages and the READMEs, run as written.
//!
//! The conventions a page follows:
//!
//! - A code block that starts with `$ fieldlink …` is a command and, up to the end of
//!   the block, exactly what it prints: standard output, then standard error. A
//!   command line ending in `\` continues on the next line.
//! - `# exit N` at the end of the command states its exit status; without it the
//!   status is 0.
//! - A `diff` block is an edit the reader makes before the commands that follow: the
//!   `--- <file>` line names the file, and each `-` line is replaced by the `+` line
//!   after it.
//!
//! Each page runs top to bottom in the root of a fresh copy of `catalog/`, so the
//! paths are the ones a reader types in the repository root and an edit never touches
//! the tree.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every page that may show a command.
fn pages() -> Vec<PathBuf> {
    let mut pages = vec![
        root().join("README.md"),
        root().join("crates/fieldlink-core/README.md"),
    ];
    let docs = root().join("site/content/docs");
    let mut found: Vec<PathBuf> = fs::read_dir(&docs)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    found.sort();
    pages.extend(found);
    pages
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A directory holding a copy of `catalog/`, removed when dropped.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("fieldlink-docs-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        copy_dir(&root().join("catalog"), &dir.join("catalog"));
        Self(dir)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The fenced code blocks of a page as `(language, first line number, lines)`.
fn blocks(text: &str) -> Vec<(String, usize, Vec<&str>)> {
    let mut blocks = Vec::new();
    let mut open: Option<(String, usize, Vec<&str>)> = None;
    for (number, line) in text.lines().enumerate() {
        match (&mut open, line.trim_start().strip_prefix("```")) {
            (None, Some(language)) => {
                open = Some((language.trim().to_owned(), number + 2, Vec::new()));
            }
            (Some(_), Some(_)) => blocks.extend(open.take()),
            (Some((_, _, lines)), None) => lines.push(line),
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "a code block is not closed");
    blocks
}

/// Applies a `diff` block: in the file its `---` line names, each `-` line becomes
/// the `+` line that follows it.
fn apply(sandbox: &Path, lines: &[&str], at: &str) {
    let file = lines
        .first()
        .and_then(|line| line.strip_prefix("--- "))
        .unwrap_or_else(|| panic!("{at}: a diff block starts with `--- <file>`"));
    let path = sandbox.join(file);
    let mut text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{at}: {file}: {e}"));
    for pair in lines[1..].chunks(2) {
        let (Some(old), Some(new)) = (
            pair.first().and_then(|line| line.strip_prefix('-')),
            pair.get(1).and_then(|line| line.strip_prefix('+')),
        ) else {
            panic!("{at}: a diff block pairs each `-` line with a `+` line");
        };
        let matches = text.lines().filter(|line| *line == old).count();
        assert_eq!(matches, 1, "{at}: `{old}` is {matches} times in {file}");
        text = text
            .lines()
            .map(|line| if line == old { new } else { line })
            .flat_map(|line| [line, "\n"])
            .collect();
    }
    fs::write(path, text).unwrap();
}

/// Runs a command block and compares status and output; returns whether it was one.
fn run(sandbox: &Path, lines: &[&str], at: &str) -> bool {
    let Some(first) = lines
        .first()
        .and_then(|line| line.strip_prefix("$ fieldlink "))
    else {
        return false;
    };
    let mut command = first.to_owned();
    let mut used = 1;
    while let Some(head) = command.strip_suffix('\\') {
        command = format!("{head}{}", lines.get(used).copied().unwrap_or_default());
        used += 1;
    }
    let (command, status) = match command.split_once("# exit ") {
        Some((command, status)) => (command, status.trim().parse().expect("an exit status")),
        None => (command.as_str(), 0),
    };
    // No example quotes an argument, so words are arguments.
    assert!(!command.contains(['"', '\'']), "{at}: quoted arguments");
    let out = Command::new(env!("CARGO_BIN_EXE_fieldlink"))
        .args(command.split_whitespace())
        .current_dir(sandbox)
        .output()
        .unwrap();
    let actual = format!(
        "{}{}",
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap()
    );
    let expected: String = lines[used..].iter().flat_map(|line| [line, "\n"]).collect();
    assert_eq!(
        actual,
        expected,
        "{at}: output of `fieldlink {}`",
        command.trim()
    );
    assert_eq!(
        out.status.code(),
        Some(status),
        "{at}: exit status of `fieldlink {}`",
        command.trim()
    );
    true
}

#[test]
fn every_command_in_the_docs_prints_what_the_docs_show() {
    let mut commands = 0;
    for page in pages() {
        let name = page.strip_prefix(root()).unwrap().display().to_string();
        let sandbox = Sandbox::new(&name.replace(['/', '\\', '.'], "-"));
        let text = fs::read_to_string(&page).unwrap();
        for (language, line, lines) in blocks(&text) {
            let at = format!("{name}:{line}");
            if language == "diff" {
                apply(&sandbox.0, &lines, &at);
            } else if run(&sandbox.0, &lines, &at) {
                commands += 1;
            } else {
                let stray = lines
                    .iter()
                    .any(|line| line.trim_start().starts_with("$ fieldlink"));
                assert!(
                    !stray,
                    "{at}: a command must be the first line of its block"
                );
            }
        }
    }
    assert!(commands >= 10, "only {commands} commands were found");
}

#[test]
fn a_wrong_output_or_status_in_a_page_fails() {
    let sandbox = Sandbox::new("must-fail");
    let check = |lines: &[&str]| {
        let dir = sandbox.0.clone();
        let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        std::panic::catch_unwind(move || {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            run(&dir, &lines, "fixture")
        })
    };
    let show = "$ fieldlink catalog show catalog/example-msb heizung  # exit 2";
    let good = "Den Auftragstyp ‚heizung‘ gibt es nicht. [unknown-job]";
    assert!(check(&[show, good]).is_ok());
    assert!(
        check(&[
            "$ fieldlink catalog show \\",
            "    catalog/example-msb heizung  # exit 2",
            good
        ])
        .is_ok()
    );
    assert!(check(&[show, "Den Auftragstyp"]).is_err());
    assert!(check(&[show, good, "more"]).is_err());
    assert!(check(&[show]).is_err());
    assert!(
        check(&[
            "$ fieldlink catalog show catalog/example-msb heizung  # exit 1",
            good
        ])
        .is_err()
    );
    assert!(check(&["$ fieldlink catalog show catalog/example-msb heizung", good]).is_err());
}

/// The schemas the command embeds are the repository's, byte for byte: a published
/// crate carries only its own directory.
#[test]
fn the_embedded_schemas_are_the_published_ones() {
    let copies = Path::new(env!("CARGO_MANIFEST_DIR")).join("schemas");
    let mut compared = 0;
    for entry in fs::read_dir(&copies).unwrap() {
        let copy = entry.unwrap().path();
        let name = copy.file_name().unwrap().to_str().unwrap().to_owned();
        let folder = if name.starts_with("job.") {
            "schemas/jobs"
        } else {
            "schemas/events/v1"
        };
        let published = root().join(folder).join(&name);
        // Outside the repository, as `cargo publish` builds it, there is nothing to compare.
        if !root().join("schemas").exists() {
            return;
        }
        assert_eq!(
            fs::read(&copy).unwrap(),
            fs::read(&published).unwrap(),
            "crates/fieldlink/schemas/{name} differs from {}",
            published.display()
        );
        compared += 1;
    }
    assert_eq!(compared, 3);
}

/// So are the result schemas the library embeds.
#[test]
fn the_library_s_result_schemas_are_the_published_ones() {
    let copies = root().join("crates/fieldlink-core/schemas/results");
    let published = root().join("schemas/results");
    if !published.exists() {
        return;
    }
    let names = |dir: &Path| {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&copies), names(&published));
    for name in names(&published) {
        assert_eq!(
            fs::read(copies.join(&name)).unwrap(),
            fs::read(published.join(&name)).unwrap(),
            "crates/fieldlink-core/schemas/results/{} differs",
            name.to_string_lossy()
        );
    }
}

/// The two types the receiver check reads are the service's.
#[test]
fn the_receiver_check_reads_the_service_s_types() {
    use fieldlinkd::kinds as catalog;
    let types =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/posting/types.rs"))
            .unwrap();
    for kind in [
        catalog::JOB_SUBMITTED.as_str(),
        catalog::JOB_FAILED.as_str(),
    ] {
        assert!(types.contains(&format!("\"{kind}\"")), "{kind}");
    }
}
