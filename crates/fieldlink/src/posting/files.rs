//! Bounded reads relative to a held directory handle.

use std::fmt;
use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

const FILE_LIMIT: u64 = 2 * 1024 * 1024;
const RUN_LIMIT: u64 = 32 * 1024 * 1024;

pub(super) struct Files {
    root: File,
    remaining: u64,
}

impl Files {
    pub(super) fn open(path: &Path) -> Result<Self, &'static str> {
        // Remove a trailing slash before opening: on Unix it would dereference a symlink.
        let path = path.components().collect::<std::path::PathBuf>();
        let root = platform::directory(&path).map_err(|_| "invalid-directory")?;
        Ok(Self {
            root,
            remaining: RUN_LIMIT,
        })
    }

    pub(super) fn read(&mut self, name: &str) -> Result<Vec<u8>, &'static str> {
        if !portable_name(name) {
            return Err("invalid-file-name");
        }
        let file = platform::entry(&self.root, name).map_err(|_| "unreadable-file")?;
        let metadata = file.metadata().map_err(|_| "unreadable-file")?;
        #[cfg(windows)]
        if !platform::ordinary(&metadata) {
            return Err("unreadable-file");
        }
        if !metadata.is_file() {
            return Err("unreadable-file");
        }
        let limit = self.remaining.min(FILE_LIMIT);
        if metadata.len() > limit {
            return Err("input-limit");
        }
        // Writers can grow an already-open file after the metadata check.
        let mut bytes = Vec::new();
        let result = file.take(limit + 1).read_to_end(&mut bytes);
        let size = bytes.len() as u64;
        self.remaining = self.remaining.saturating_sub(size);
        result.map_err(|_| "unreadable-file")?;
        if size > limit {
            return Err("input-limit");
        }
        Ok(bytes)
    }
}

#[cfg(unix)]
mod platform {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::fs::File;
    use std::io;
    use std::path::Path;

    pub(super) fn directory(path: &Path) -> io::Result<File> {
        Ok(open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?
        .into())
    }

    pub(super) fn entry(dir: &File, name: &str) -> io::Result<File> {
        // A FIFO must return before a writer connects so its type can be checked.
        let flags =
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
        Ok(openat(dir, name, flags, Mode::empty())?.into())
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::path::{Component, Path, Prefix};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };

    pub(super) fn directory(path: &Path) -> io::Result<File> {
        if let Some(Component::Prefix(prefix)) = path.components().next()
            && !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_dir() || !ordinary(&meta) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(file)
    }

    pub(super) fn entry(dir: &File, name: &str) -> io::Result<File> {
        fs_at::OpenOptions::default()
            .read(true)
            .follow(false)
            .open_at(dir, name)
    }

    pub(super) fn ordinary(meta: &Metadata) -> bool {
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }
}

fn portable_name(name: &str) -> bool {
    if !(1..=255).contains(&name.len())
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        );
    !reserved
}

/// Decode unambiguous JSON without disclosing input in parser errors.
pub(super) fn json(bytes: &[u8]) -> Result<Value, &'static str> {
    if bytes.len() as u64 > FILE_LIMIT {
        return Err("input-limit");
    }
    serde_json::from_slice::<UniqueValue>(bytes)
        .map(|v| v.0)
        .map_err(|_| "invalid-json")
}

struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_any(UniqueVisitor).map(Self)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Value;

    fn expecting(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str("JSON with unique object keys")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("invalid number"))
    }
    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(UniqueValue(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(de::Error::custom("duplicate key"));
            }
            values.insert(key, map.next_value::<UniqueValue>()?.0);
        }
        Ok(Value::Object(values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_regular_flat_files_and_refuses_paths_and_reserved_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("case-01_v1.json"), "ok").unwrap();
        fs::create_dir(dir.path().join("subdir")).unwrap();
        let mut files = Files::open(dir.path()).unwrap();
        assert_eq!(files.read("case-01_v1.json").unwrap(), b"ok");
        for name in [
            "",
            ".",
            "..",
            "../secret",
            "subdir/file",
            "subdir\\file",
            "/input",
            "C:stream",
            "https://host/x",
            "x:y",
            "file.",
            "con.json",
            "LPT1",
        ] {
            assert_eq!(files.read(name), Err("invalid-file-name"));
        }
        assert_eq!(files.read("subdir"), Err("unreadable-file"));
        assert_eq!(files.read("missing-private-name"), Err("unreadable-file"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_and_keeps_the_selected_directory_after_rename() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("trial");
        let moved = dir.path().join("moved");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("good"), "original").unwrap();
        fs::write(dir.path().join("outside"), "private").unwrap();
        symlink("good", root.join("inside-link")).unwrap();
        symlink("../outside", root.join("outside-link")).unwrap();
        symlink(&root, dir.path().join("root-link")).unwrap();
        assert!(matches!(
            Files::open(&dir.path().join("root-link")),
            Err("invalid-directory")
        ));
        assert!(matches!(
            Files::open(&dir.path().join("root-link/.")),
            Err("invalid-directory")
        ));
        let mut files = Files::open(&root).unwrap();
        assert_eq!(files.read("inside-link"), Err("unreadable-file"));
        assert_eq!(files.read("outside-link"), Err("unreadable-file"));
        fs::rename(&root, &moved).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("good"), "replacement").unwrap();
        assert_eq!(files.read("good").unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_fifo_without_waiting_for_a_writer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipe");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            Files::open(dir.path()).unwrap().read("pipe"),
            Err("unreadable-file")
        );
    }

    #[test]
    fn enforces_individual_and_cumulative_byte_limits() {
        let dir = tempfile::tempdir().unwrap();
        fs::File::create(dir.path().join("large"))
            .unwrap()
            .set_len(FILE_LIMIT + 1)
            .unwrap();
        fs::File::create(dir.path().join("full"))
            .unwrap()
            .set_len(FILE_LIMIT)
            .unwrap();
        fs::write(dir.path().join("manifest.json"), b"x").unwrap();
        let mut files = Files::open(dir.path()).unwrap();
        assert_eq!(files.read("large"), Err("input-limit"));
        assert_eq!(files.read("manifest.json").unwrap(), b"x");
        for _ in 1..RUN_LIMIT / FILE_LIMIT {
            assert_eq!(files.read("full").unwrap().len() as u64, FILE_LIMIT);
        }
        assert_eq!(files.read("full"), Err("input-limit"));
        let mut exact = Files::open(dir.path()).unwrap();
        for _ in 0..RUN_LIMIT / FILE_LIMIT {
            assert_eq!(exact.read("full").unwrap().len() as u64, FILE_LIMIT);
        }
        assert_eq!(exact.read("manifest.json"), Err("input-limit"));
    }

    #[test]
    fn rejects_nested_duplicate_keys_and_trailing_input_without_disclosure() {
        assert_eq!(json(br#"[{"key":1,"\u006bey":2}]"#), Err("invalid-json"));
        assert_eq!(json(b"{} private-content"), Err("invalid-json"));
        assert_eq!(
            json(b"[null, -2, 4, 1.25, true]"),
            Ok(serde_json::json!([null, -2, 4, 1.25, true]))
        );
        let nested = format!("{}null{}", "[".repeat(160), "]".repeat(160));
        assert_eq!(json(nested.as_bytes()), Err("invalid-json"));
    }
}
