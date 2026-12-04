//! The deployment's signing key file: its 32-byte seed read from a file of its own,
//! never shown in a log or a refusal. What signs is the domain's key, which the daemon
//! makes from the seed; `fieldlink record keygen` writes the file. No domain here.

use std::fmt;
use std::io;
use std::path::Path;

/// Why a key file is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFault {
    /// No file at the path.
    Missing,
    /// The file cannot be read.
    Unreadable,
    /// Not 64 hex digits and an optional final newline.
    Malformed,
    /// Group or others may read or write it.
    TooOpen,
    /// It holds the published development key; the daemon, which knows that key,
    /// decides this one.
    Development,
}

impl KeyFault {
    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
            Self::Malformed => "malformed",
            Self::TooOpen => "too-open",
            Self::Development => "development",
        }
    }

    /// Why the start is refused, for the operator.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Missing => {
                "the signing key file does not exist; `fieldlink record keygen` makes one"
            }
            Self::Unreadable => "the signing key file cannot be read",
            Self::Malformed => "the signing key file holds not exactly 64 hex digits",
            Self::TooOpen => "the signing key file may be read by group or others; chmod 600 it",
            Self::Development => {
                "the signing key file holds the published development key, which proves nothing"
            }
        }
    }
}

impl fmt::Display for KeyFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for KeyFault {}

/// Lower-case hex of `bytes`.
#[cfg(test)]
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// A seed of 32 bytes; `Debug` never shows it.
pub struct Seed(pub [u8; 32]);

impl fmt::Debug for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seed(…)")
    }
}

impl Drop for Seed {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// Reads the key file at `path`: 64 hex digits of the seed and an optional final
/// newline, readable by its owner only.
pub fn read_seed(path: &Path) -> Result<Seed, KeyFault> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(KeyFault::Missing),
        Err(_) => return Err(KeyFault::Unreadable),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(path)
            .map_err(|_| KeyFault::Unreadable)?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(KeyFault::TooOpen);
        }
    }
    let text = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
    if text.len() != 64 {
        return Err(KeyFault::Malformed);
    }
    let digit = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut seed = Seed([0_u8; 32]);
    for (index, pair) in text.chunks_exact(2).enumerate() {
        let (Some(high), Some(low)) = (digit(pair[0]), digit(pair[1])) else {
            return Err(KeyFault::Malformed);
        };
        seed.0[index] = (high << 4) | low;
    }
    Ok(seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> std::path::PathBuf {
        let mut name = [0_u8; 8];
        getrandom::fill(&mut name).unwrap();
        let dir = std::env::temp_dir().join(format!("fieldlink-signing-{}", hex(&name)));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn write(path: &Path, text: &str, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn each_fault_of_a_key_file_is_named() {
        let dir = dir();
        let path = dir.join("key");
        assert_eq!(read_seed(&path).unwrap_err(), KeyFault::Missing);
        write(&path, &format!("{}\n", "ab".repeat(32)), 0o644);
        assert_eq!(read_seed(&path).unwrap_err(), KeyFault::TooOpen);
        write(&path, "not a key\n", 0o600);
        assert_eq!(read_seed(&path).unwrap_err(), KeyFault::Malformed);
        write(&path, &format!("{}\n\n", "ab".repeat(32)), 0o600);
        assert_eq!(read_seed(&path).unwrap_err(), KeyFault::Malformed);
        write(&path, &"xy".repeat(32), 0o600);
        assert_eq!(read_seed(&path).unwrap_err(), KeyFault::Malformed);
        write(&path, &"ab".repeat(32), 0o600);
        assert_eq!(read_seed(&path).unwrap().0, [0xab; 32]);
        assert_eq!(read_seed(&dir).unwrap_err(), KeyFault::Unreadable);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn debug_never_shows_the_seed() {
        assert_eq!(format!("{:?}", Seed([0x5a; 32])), "Seed(…)");
    }
}
