//! A directory of files named by the SHA-256 digest of their bytes, private to the
//! service's user. What is read back is hashed again, so a changed file is not served.
//! A file may have variants (a smaller picture): each is stored like any file, and a
//! small file beside the original names it, so it is checked the same way.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The prefix of a digest.
const PREFIX: &str = "sha256:";

/// `sha256:` and 64 lower-case hex digits over `bytes`.
pub fn digest_of(bytes: &[u8]) -> String {
    let mut out = String::from(PREFIX);
    for byte in Sha256::digest(bytes) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The 64 hex digits of a digest; `None` for anything that is not `sha256:` and 64
/// lower-case hex digits. Nothing else ever becomes part of a path.
pub fn hex_of(digest: &str) -> Option<&str> {
    let hex = digest.strip_prefix(PREFIX)?;
    let well_formed = hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    well_formed.then_some(hex)
}

/// The store.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// Opens the store in `dir`, creating it for the service's user alone.
    pub fn open(dir: &Path) -> io::Result<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // A directory that existed keeps its mode unless it is set.
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    /// `<dir>/<first two hex>/<64 hex>`.
    fn path(&self, hex: &str) -> PathBuf {
        self.dir.join(&hex[..2]).join(hex)
    }

    /// Stores `bytes` and returns their digest. The file appears under its name whole
    /// or not at all: it is written beside it, flushed to disk and renamed. A file
    /// of that name with other bytes is replaced.
    pub fn put(&self, bytes: &[u8]) -> io::Result<String> {
        let digest = digest_of(bytes);
        let hex = &digest[PREFIX.len()..];
        let path = self.path(hex);
        // The same bytes are the same file, unless what lies there has changed.
        if fs::read(&path).is_ok_and(|held| held == bytes) {
            return Ok(digest);
        }
        self.write(hex, &path, bytes).map(|()| digest)
    }

    /// Writes `bytes` to `path` in the shard of `hex`, whole or not at all.
    fn write(&self, hex: &str, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let shard = self.dir.join(&hex[..2]);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&shard)?;
        let mut suffix = [0_u8; 8];
        getrandom::fill(&mut suffix).map_err(io::Error::other)?;
        let temp = shard.join(format!(".{hex}.{}", crate::auth::hex(&suffix)));
        let written = (|| {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::rename(&temp, path)?;
            // The name is on disk once its directory is.
            fs::File::open(&shard)?.sync_all()
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }

    /// `<dir>/<first two hex>/<64 hex>.<variant>`, for a variant of lower-case
    /// letters and digits; `None` for anything else.
    fn variant_path(&self, digest: &str, variant: &str) -> Option<(String, PathBuf)> {
        let hex = hex_of(digest)?;
        let plain = !variant.is_empty()
            && variant
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
        plain.then(|| {
            let path = self.dir.join(&hex[..2]).join(format!("{hex}.{variant}"));
            (hex.to_owned(), path)
        })
    }

    /// Stores `bytes` as `variant` of the file under `digest`.
    pub fn put_variant(&self, digest: &str, variant: &str, bytes: &[u8]) -> io::Result<()> {
        let (hex, path) = self
            .variant_path(digest, variant)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let stored = self.put(bytes)?;
        self.write(&hex, &path, stored.as_bytes())
    }

    /// The bytes of `variant` of the file under `digest`, checked like any file.
    pub fn get_variant(&self, digest: &str, variant: &str) -> Option<Vec<u8>> {
        let (_, path) = self.variant_path(digest, variant)?;
        self.get(fs::read_to_string(path).ok()?.trim())
    }

    /// The bytes stored under `digest`. `None` for a digest that is not one, for a
    /// file that is not there, and for a file whose bytes no longer hash to its name.
    pub fn get(&self, digest: &str) -> Option<Vec<u8>> {
        let hex = hex_of(digest)?;
        let bytes = fs::read(self.path(hex)).ok()?;
        if digest_of(&bytes) != digest {
            tracing::error!(digest, "a stored file does not match its digest");
            return None;
        }
        Some(bytes)
    }

    /// Removes the file stored under `digest` with its variants; one that is not
    /// there is no error.
    pub fn delete(&self, digest: &str) -> io::Result<()> {
        let Some(hex) = hex_of(digest) else {
            return Ok(());
        };
        let gone = |result: io::Result<()>| match result {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        let named = format!("{hex}.");
        if let Ok(entries) = fs::read_dir(self.dir.join(&hex[..2])) {
            for entry in entries {
                let path = entry?.path();
                let variant = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&named));
                if !variant {
                    continue;
                }
                if let Some(held) = fs::read_to_string(&path).ok().as_deref().map(str::trim)
                    && let Some(held) = hex_of(held)
                {
                    gone(fs::remove_file(self.path(held)))?;
                }
                gone(fs::remove_file(&path))?;
            }
        }
        gone(fs::remove_file(self.path(hex)))
    }

    /// Removes every stored file.
    pub fn clear(&self) -> io::Result<()> {
        for shard in fs::read_dir(&self.dir)? {
            let shard = shard?.path();
            if shard.is_dir() {
                fs::remove_dir_all(shard)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own under the system's, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("fieldlink-blobs-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_file_is_stored_under_its_digest_for_the_service_alone() {
        let scratch = Scratch::new("put");
        let store = Store::open(&scratch.0.join("deep/blobs")).unwrap();
        let dir = scratch.0.join("deep/blobs");
        assert_eq!(mode(&dir), 0o700);
        let digest = store.put(b"photo").unwrap();
        assert_eq!(digest, digest_of(b"photo"));
        let hex = hex_of(&digest).unwrap();
        let path = dir.join(&hex[..2]).join(hex);
        assert_eq!(fs::read(&path).unwrap(), b"photo");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(store.get(&digest).as_deref(), Some(&b"photo"[..]));
        // The same bytes are the same file; nothing temporary is left beside it.
        assert_eq!(store.put(b"photo").unwrap(), digest);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        // A file that changed on disk is written anew.
        fs::write(&path, b"another picture").unwrap();
        assert_eq!(store.put(b"photo").unwrap(), digest);
        assert_eq!(store.get(&digest).as_deref(), Some(&b"photo"[..]));
        // An existing directory with a wider mode is narrowed.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        Store::open(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn only_a_digest_names_a_file() {
        let scratch = Scratch::new("names");
        let store = Store::open(&scratch.0).unwrap();
        let digest = store.put(b"photo").unwrap();
        let hex = hex_of(&digest).unwrap().to_owned();
        fs::write(scratch.0.join("secret"), b"not a photo").unwrap();
        for bad in [
            String::new(),
            hex.clone(),
            format!("sha256:{}", hex.to_uppercase()),
            format!("SHA256:{hex}"),
            format!("sha256:{}", &hex[1..]),
            format!("sha256:{hex}0"),
            format!("sha256:{}/../{hex}", &hex[..2]),
            format!("sha256:../{}", &hex[3..]),
            "sha256:../secret".to_owned(),
            format!("sha256:{}..", &hex[2..]),
            format!("sha256:{}\\{}", &hex[..2], &hex[3..]),
            format!("sha256:{}\0", &hex[1..]),
            format!("sha512:{hex}"),
            format!(" sha256:{hex}"),
            format!("sha256:{}g", &hex[1..]),
        ] {
            assert_eq!(hex_of(&bad), None, "{bad:?}");
            assert_eq!(store.get(&bad), None, "{bad:?}");
            store.delete(&bad).unwrap();
        }
        assert!(store.get(&digest).is_some());
        assert!(scratch.0.join("secret").exists());
    }

    #[test]
    fn a_changed_file_is_not_served() {
        let scratch = Scratch::new("changed");
        let store = Store::open(&scratch.0).unwrap();
        let digest = store.put(b"photo").unwrap();
        let hex = hex_of(&digest).unwrap();
        let path = scratch.0.join(&hex[..2]).join(hex);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&path, b"another picture").unwrap();
        assert_eq!(store.get(&digest), None);
        assert_eq!(store.get(&digest_of(b"never stored")), None);
    }

    #[test]
    fn files_are_deleted_one_by_one_or_all() {
        let scratch = Scratch::new("delete");
        let store = Store::open(&scratch.0).unwrap();
        let (a, b) = (store.put(b"a").unwrap(), store.put(b"b").unwrap());
        store.delete(&a).unwrap();
        store.delete(&a).unwrap();
        assert_eq!(store.get(&a), None);
        assert!(store.get(&b).is_some());
        store.put(b"c").unwrap();
        store.clear().unwrap();
        assert_eq!(store.get(&b), None);
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
        // The store goes on after it was emptied.
        let again = store.put(b"b").unwrap();
        assert_eq!(again, b);
        assert!(store.get(&b).is_some());
    }

    #[test]
    fn a_variant_is_checked_like_a_file_and_goes_with_its_original() {
        let scratch = Scratch::new("variant");
        let store = Store::open(&scratch.0).unwrap();
        let original = store.put(b"large").unwrap();
        assert_eq!(store.get_variant(&original, "w480"), None);
        store.put_variant(&original, "w480", b"small").unwrap();
        assert_eq!(
            store.get_variant(&original, "w480").as_deref(),
            Some(&b"small"[..])
        );
        for bad in ["", "W480", "w480/..", "../x", "w 4"] {
            assert_eq!(store.get_variant(&original, bad), None, "{bad:?}");
            assert!(store.put_variant(&original, bad, b"x").is_err(), "{bad:?}");
        }
        // A changed variant is not served.
        let small = digest_of(b"small");
        let hex = hex_of(&small).unwrap();
        let path = scratch.0.join(&hex[..2]).join(hex);
        fs::write(&path, b"other").unwrap();
        assert_eq!(store.get_variant(&original, "w480"), None);
        store.put_variant(&original, "w480", b"small").unwrap();
        store.delete(&original).unwrap();
        assert_eq!(store.get_variant(&original, "w480"), None);
        assert_eq!(store.get(&small), None);
        let left: usize = fs::read_dir(&scratch.0)
            .unwrap()
            .map(|shard| fs::read_dir(shard.unwrap().path()).unwrap().count())
            .sum();
        assert_eq!(left, 0);
    }
}
