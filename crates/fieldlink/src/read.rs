//! Reading a catalogue directory: regular files inside it, and nothing else.

use std::fs;
use std::path::{Path, PathBuf};

use fieldlink_core::SourceFile;
use fieldlink_core::limits::{MAX_FILE_BYTES, MAX_FILES};

/// Why a directory or a file was not read. Carries paths, never content.
#[derive(Debug)]
pub enum ReadError {
    /// The path is not a directory that can be read.
    NotADirectory(String),
    /// A symbolic link is broken or resolves outside the catalogue directory.
    LinkLeavesDirectory(String),
    /// A file is above the size limit; it was not opened.
    TooLarge(String),
    /// A file is not UTF-8 text.
    NotText(String),
    /// A file could not be read.
    Unreadable(String),
}

/// Directories nest this deep at most; a catalogue has two levels.
const MAX_DEPTH: usize = 8;

/// The catalogue's files with paths relative to `dir`, in sorted order.
///
/// Only `.toml` files are opened. Reading stops one file past the limit, which the compiler then names.
pub fn catalogue(dir: &Path) -> Result<Vec<SourceFile>, ReadError> {
    let shown = dir.display().to_string();
    let root = fs::canonicalize(dir).map_err(|_| ReadError::NotADirectory(shown.clone()))?;
    if !root.is_dir() {
        return Err(ReadError::NotADirectory(shown));
    }
    let mut files = Vec::new();
    walk(&root, &root, "", 0, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn walk(
    root: &Path,
    dir: &Path,
    prefix: &str,
    depth: usize,
    files: &mut Vec<SourceFile>,
) -> Result<(), ReadError> {
    let unreadable = || {
        ReadError::Unreadable(if prefix.is_empty() {
            ".".to_owned()
        } else {
            prefix.to_owned()
        })
    };
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|_| unreadable())?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(|_| unreadable())?;
    entries.sort();
    for path in entries {
        if files.len() > MAX_FILES {
            return Ok(());
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Err(ReadError::Unreadable(prefix.to_owned()));
        };
        let relative = format!("{prefix}{name}");
        let meta =
            fs::symlink_metadata(&path).map_err(|_| ReadError::Unreadable(relative.clone()))?;
        let is_file = if meta.file_type().is_symlink() {
            // A link may point at a file of the catalogue, never out of it.
            let target = fs::canonicalize(&path)
                .ok()
                .filter(|target| target.starts_with(root))
                .ok_or_else(|| ReadError::LinkLeavesDirectory(relative.clone()))?;
            target.is_file()
        } else if meta.is_dir() {
            if depth < MAX_DEPTH {
                walk(root, &path, &format!("{relative}/"), depth + 1, files)?;
            }
            false
        } else {
            meta.is_file()
        };
        let is_toml = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));
        if is_file && is_toml {
            files.push(SourceFile {
                text: text(&path, &relative)?,
                path: relative,
            });
        }
    }
    Ok(())
}

/// A file's text, refused before it is opened if it is above the size limit.
fn text(path: &Path, shown: &str) -> Result<String, ReadError> {
    let meta = fs::metadata(path).map_err(|_| ReadError::Unreadable(shown.to_owned()))?;
    if !meta.is_file() {
        return Err(ReadError::Unreadable(shown.to_owned()));
    }
    if meta.len() > MAX_FILE_BYTES as u64 {
        return Err(ReadError::TooLarge(shown.to_owned()));
    }
    let bytes = fs::read(path).map_err(|_| ReadError::Unreadable(shown.to_owned()))?;
    String::from_utf8(bytes).map_err(|_| ReadError::NotText(shown.to_owned()))
}

/// The text of a records file given on the command line.
pub fn record(path: &Path) -> Result<String, ReadError> {
    text(path, &path.display().to_string())
}
