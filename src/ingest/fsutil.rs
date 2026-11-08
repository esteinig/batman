// SPDX-License-Identifier: AGPL-3.0-or-later
//! File helpers: case-insensitive lookup, stable reads and hashing.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::model::provenance::InputFile;

/// Attempts to get two identical metadata readings around a read.
const STABLE_READ_ATTEMPTS: u32 = 3;
/// Pause between attempts.
const STABLE_READ_PAUSE: Duration = Duration::from_millis(250);

/// Finds `name` in `dir`, ignoring ASCII case.
///
/// Returns `Ok(None)` when no file matches.
///
/// # Errors
///
/// [`Error::Io`] if `dir` cannot be listed; [`Error::Format`] if more than one file matches,
/// since batman cannot know which one ROBIN wrote last.
///
/// Implements: SRS-ING-001
pub fn find_ci(dir: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(Error::io(dir))? {
        let entry = entry.map_err(Error::io(dir))?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
            && entry
                .file_type()
                .map_err(Error::io(entry.path()))?
                .is_file()
        {
            found.push(entry.path());
        }
    }
    found.sort();
    match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        _ => Err(Error::format(
            dir,
            format!("several files match {name} (case-insensitive): {found:?}"),
        )),
    }
}

/// Reads a whole file and records its size, modification time and SHA-256.
///
/// The size and modification time are read before and after the content. If they differ, or
/// the content length differs from the size, the read is retried; after
/// three attempts the file is reported as unstable, because ROBIN may still be writing it.
///
/// # Errors
///
/// [`Error::Io`] if the file cannot be read; [`Error::UnstableInput`] if it keeps changing.
///
/// Implements: SRS-ING-005
pub fn read_stable(path: &Path) -> Result<(Vec<u8>, InputFile)> {
    for attempt in 1..=STABLE_READ_ATTEMPTS {
        let before = stamp(path)?;
        let bytes = fs::read(path).map_err(Error::io(path))?;
        let after = stamp(path)?;
        if before == after && u64::try_from(bytes.len()).ok() == Some(after.0) {
            let modified = Timestamp::try_from(after.1)
                .map_err(|e| Error::format(path, format!("modification time out of range: {e}")))?;
            let file = InputFile {
                path: path.display().to_string(),
                size: after.0,
                modified,
                sha256: sha256_hex(&bytes),
            };
            return Ok((bytes, file));
        }
        log::debug!("{} changed while read (attempt {attempt})", path.display());
        if attempt < STABLE_READ_ATTEMPTS {
            thread::sleep(STABLE_READ_PAUSE);
        }
    }
    Err(Error::UnstableInput {
        path: path.to_path_buf(),
    })
}

fn stamp(path: &Path) -> Result<(u64, SystemTime)> {
    let meta = fs::metadata(path).map_err(Error::io(path))?;
    let modified = meta.modified().map_err(Error::io(path))?;
    Ok((meta.len(), modified))
}

/// SHA-256 of `bytes` as lower-case hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Writes `bytes` to a new file at `path` and makes it read-only.
///
/// # Errors
///
/// [`Error::Exists`] if `path` exists (records are never overwritten); [`Error::Io`] if the
/// file cannot be written.
///
/// Implements: SRS-SNP-004
pub fn write_new_read_only(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(Error::io(parent))?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| {
            if source.kind() == std::io::ErrorKind::AlreadyExists {
                Error::Exists {
                    path: path.to_path_buf(),
                }
            } else {
                Error::Io {
                    path: path.to_path_buf(),
                    source,
                }
            }
        })?;
    file.write_all(bytes).map_err(Error::io(path))?;
    file.sync_all().map_err(Error::io(path))?;
    let mut permissions = file.metadata().map_err(Error::io(path))?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).map_err(Error::io(path))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{find_ci, read_stable, sha256_hex, write_new_read_only};
    use crate::error::Error;

    /// Verifies: SRS-ING-001
    #[test]
    fn finds_files_ignoring_case() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("nanodx_scores.csv"), "x").unwrap();
        let found = find_ci(dir.path(), "NanoDX_scores.csv").unwrap().unwrap();
        assert!(found.ends_with("nanodx_scores.csv"));
        assert!(
            find_ci(dir.path(), "PanNanoDX_scores.csv")
                .unwrap()
                .is_none()
        );
    }

    /// Verifies: SRS-ING-001
    #[test]
    fn ambiguous_case_variants_are_an_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("nanodx_scores.csv"), "x").unwrap();
        fs::write(dir.path().join("NanoDX_scores.csv"), "y").unwrap();
        if fs::read_dir(dir.path()).unwrap().count() < 2 {
            return; // case-insensitive file system: only one file exists
        }
        assert!(matches!(
            find_ci(dir.path(), "NanoDX_scores.csv"),
            Err(Error::Format { .. })
        ));
    }

    /// Verifies: SRS-ING-005
    #[test]
    fn stable_read_records_size_and_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.csv");
        fs::write(&path, "abc").unwrap();
        let (bytes, file) = read_stable(&path).unwrap();
        assert_eq!(bytes, b"abc");
        assert_eq!(file.size, 3);
        assert_eq!(
            file.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(file.sha256, sha256_hex(b"abc"));
    }

    /// Verifies: SRS-SNP-004
    #[test]
    fn records_are_written_once_and_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out/snap.json");
        write_new_read_only(&path, b"{}").unwrap();
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        assert!(matches!(
            write_new_read_only(&path, b"{}"),
            Err(Error::Exists { .. })
        ));
    }
}
