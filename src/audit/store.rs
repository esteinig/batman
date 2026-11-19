// SPDX-License-Identifier: AGPL-3.0-or-later
//! The append-only report store (decision D10).
//!
//! ```text
//! <store>/batman-store.toml                 marker: laboratory and report ID prefix
//! <store>/reports/<id>/v<n>/report.pdf      the released PDF
//!                         /model.json       the report model it was typeset from
//!                         /snapshot.json    the snapshot
//!                         /request.json     the request
//!                         /review.toml      the review
//!                         /history-<k>.json earlier snapshots given with --history
//!                         /manifest.json    hashes and authorisation, written last
//!                         /superseded.json  added when a newer version is issued
//! ```
//!
//! Report IDs are `<prefix>-<year>-<5 digits>`, numbered per prefix and year in the order they
//! are issued; a report directory and a version directory are each created exclusively, so two
//! people authorising at once never get the same ID or version. Every file is written once and
//! made read-only. batman never deletes or changes a stored file; disposal follows the
//! laboratory's records policy.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::audit::manifest::{Manifest, StoredFile, Superseded, names};
use crate::error::{Error, Result};
use crate::ingest::fsutil::{sha256_hex, write_new_read_only};

/// Name of the marker file at the root of a store.
pub const MARKER: &str = "batman-store.toml";

/// Marker schema.
pub const STORE_SCHEMA: &str = "batman.store/1";

/// Contents of [`MARKER`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    /// Always [`STORE_SCHEMA`].
    pub schema: String,
    /// Laboratory name.
    pub laboratory: String,
    /// Report ID prefix of the laboratory.
    pub report_id_prefix: String,
    /// When the store was created.
    pub created: Timestamp,
}

/// An opened store.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    marker: Marker,
}

/// A version directory and what is in it.
#[derive(Debug, Clone)]
pub struct Version {
    /// Version number.
    pub number: u32,
    /// Directory.
    pub dir: PathBuf,
    /// Manifest; `None` when the issue was interrupted (the version was never issued).
    pub manifest: Option<Manifest>,
    /// Supersession record, if any.
    pub superseded: Option<Superseded>,
}

impl Store {
    /// Creates a store at `root`, which must not exist or be an empty directory.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if `root` holds anything, [`Error::Io`] if it cannot be created.
    ///
    /// Implements: SRS-AUD-001
    pub fn init(root: &Path, laboratory: &str, prefix: &str, now: Timestamp) -> Result<Self> {
        if root.exists() {
            let mut entries = fs::read_dir(root).map_err(Error::io(root))?;
            if entries.next().is_some() {
                return Err(Error::Store {
                    path: root.to_path_buf(),
                    message: "is not empty; a new store needs an empty or new directory".into(),
                });
            }
        } else {
            fs::create_dir_all(root).map_err(Error::io(root))?;
        }
        let marker = Marker {
            schema: STORE_SCHEMA.into(),
            laboratory: laboratory.into(),
            report_id_prefix: prefix.into(),
            created: now,
        };
        let text = toml::to_string(&marker).map_err(|e| Error::Store {
            path: root.to_path_buf(),
            message: format!("cannot write the marker: {e}"),
        })?;
        let reports = root.join("reports");
        fs::create_dir(&reports).map_err(Error::io(&reports))?;
        write_new_read_only(&root.join(MARKER), text.as_bytes())?;
        Ok(Self {
            root: root.to_path_buf(),
            marker,
        })
    }

    /// Opens the store at `root`. Refuses a directory without the marker, so an unmounted
    /// share is never written to by mistake, and a store of another prefix.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the marker is missing or invalid or its prefix is not `prefix`.
    ///
    /// Implements: SRS-AUD-001
    pub fn open(root: &Path, prefix: Option<&str>) -> Result<Self> {
        let path = root.join(MARKER);
        let text = fs::read_to_string(&path).map_err(|e| Error::Store {
            path: root.to_path_buf(),
            message: if e.kind() == ErrorKind::NotFound {
                format!("is not a batman store (no {MARKER}); is the share mounted? Create a store with `batman store-init`")
            } else {
                format!("cannot read {MARKER}: {e}")
            },
        })?;
        let marker: Marker = toml::from_str(&text).map_err(|e| Error::Store {
            path: path.clone(),
            message: format!("invalid store marker: {}", e.message()),
        })?;
        if marker.schema != STORE_SCHEMA {
            return Err(Error::Store {
                path,
                message: format!("unsupported store schema {:?}", marker.schema),
            });
        }
        if let Some(p) = prefix
            && p != marker.report_id_prefix
        {
            return Err(Error::Store {
                path,
                message: format!(
                    "store is for report ID prefix {:?}, lab.toml has {p:?}",
                    marker.report_id_prefix
                ),
            });
        }
        Ok(Self {
            root: root.to_path_buf(),
            marker,
        })
    }

    /// Root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The marker.
    #[must_use]
    pub fn marker(&self) -> &Marker {
        &self.marker
    }

    fn reports_dir(&self) -> PathBuf {
        self.root.join("reports")
    }

    /// Directory of report `id`.
    #[must_use]
    pub fn report_dir(&self, id: &str) -> PathBuf {
        self.reports_dir().join(id)
    }

    /// IDs of every stored report, sorted.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the store cannot be listed.
    pub fn report_ids(&self) -> Result<Vec<String>> {
        let dir = self.reports_dir();
        let mut ids: Vec<String> = fs::read_dir(&dir)
            .map_err(Error::io(&dir))?
            .filter_map(std::result::Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// The next free ID for `year` after any already taken (does not reserve it).
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the store cannot be listed, [`Error::Store`] if the year's numbers are
    /// used up.
    ///
    /// Implements: SRS-AUD-001
    pub fn next_id(&self, year: i16) -> Result<String> {
        let stem = format!("{}-{year}-", self.marker.report_id_prefix);
        let last = self
            .report_ids()?
            .iter()
            .filter_map(|id| id.strip_prefix(&stem)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        if last >= 99_999 {
            return Err(Error::Store {
                path: self.reports_dir(),
                message: format!("no report numbers left for {stem}"),
            });
        }
        Ok(format!("{stem}{:05}", last + 1))
    }

    /// Creates the directory of report `id` and its version 1, exclusively.
    ///
    /// Returns `None` if another issue took the ID first.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] for any other failure.
    ///
    /// Implements: SRS-AUD-001
    pub fn reserve_report(&self, id: &str) -> Result<Option<PathBuf>> {
        let dir = self.report_dir(id);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(None),
            Err(e) => return Err(Error::io(&dir)(e)),
        }
        self.reserve_version(id, 1).map(Some)
    }

    /// Creates the directory of `version` of report `id`, exclusively.
    ///
    /// # Errors
    ///
    /// [`Error::Exists`] if the version exists (someone else amended first), [`Error::Io`]
    /// for any other failure.
    ///
    /// Implements: SRS-AUD-001
    pub fn reserve_version(&self, id: &str, version: u32) -> Result<PathBuf> {
        let dir = self.report_dir(id).join(format!("v{version}"));
        fs::create_dir(&dir).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                Error::Exists { path: dir.clone() }
            } else {
                Error::io(&dir)(e)
            }
        })?;
        Ok(dir)
    }

    /// Every version of report `id`, oldest first.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the report is not in the store or a record is unreadable.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let dir = self.report_dir(id);
        if !dir.is_dir() {
            return Err(Error::Store {
                path: self.root.clone(),
                message: format!("report {id} is not in this store"),
            });
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir).map_err(Error::io(&dir))? {
            let entry = entry.map_err(Error::io(&dir))?;
            let name = entry.file_name();
            let Some(number) = name
                .to_str()
                .and_then(|n| n.strip_prefix('v'))
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let vdir = entry.path();
            out.push(Version {
                number,
                manifest: read_json(&vdir.join(names::MANIFEST))?,
                superseded: read_json(&vdir.join(names::SUPERSEDED))?,
                dir: vdir,
            });
        }
        out.sort_by_key(|v| v.number);
        Ok(out)
    }

    /// The latest issued version of report `id` (with a manifest).
    ///
    /// # Errors
    ///
    /// As [`Store::versions`], and [`Error::Store`] if no version was issued.
    pub fn current(&self, id: &str) -> Result<Version> {
        self.versions(id)?
            .into_iter()
            .rev()
            .find(|v| v.manifest.is_some())
            .ok_or_else(|| Error::Store {
                path: self.report_dir(id),
                message: format!("report {id} has no issued version"),
            })
    }
}

/// Reads a JSON record if the file exists.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| Error::Store {
                path: path.to_path_buf(),
                message: format!("unreadable record: {e}"),
            }),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(path)(e)),
    }
}

/// Writes `bytes` as `name` in `dir` (once, read-only) and records it.
///
/// # Errors
///
/// [`Error::Exists`] if the file exists, [`Error::Io`] if it cannot be written.
///
/// Implements: SRS-AUD-001
pub fn put(dir: &Path, name: &str, bytes: &[u8]) -> Result<StoredFile> {
    write_new_read_only(&dir.join(name), bytes)?;
    Ok(StoredFile {
        name: name.into(),
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes),
    })
}

/// Writes `value` as pretty JSON with a final newline (once, read-only).
///
/// # Errors
///
/// As [`put`].
pub fn put_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<StoredFile> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| Error::Store {
        path: dir.join(name),
        message: format!("cannot serialise: {e}"),
    })?;
    bytes.push(b'\n');
    put(dir, name, &bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{MARKER, Store};

    /// Verifies: SRS-AUD-001
    #[test]
    fn stores_need_their_marker_and_number_reports_per_year() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("store");
        let now = "2026-11-03T16:00:00Z".parse().unwrap();
        // An unmarked directory (e.g. an unmounted share) is refused.
        std::fs::create_dir(&root).unwrap();
        let err = Store::open(&root, Some("TST")).unwrap_err();
        assert!(err.to_string().contains("not a batman store"));
        assert_eq!(err.exit_code(), 4);
        let store = Store::init(&root, "Lab", "TST", now).unwrap();
        assert!(root.join(MARKER).is_file());
        assert!(Store::init(&root, "Lab", "TST", now).is_err());
        assert!(Store::open(&root, Some("OTH")).is_err());
        assert_eq!(store.next_id(2026).unwrap(), "TST-2026-00001");
        let v1 = store.reserve_report("TST-2026-00001").unwrap().unwrap();
        assert!(v1.ends_with("v1"));
        assert!(store.reserve_report("TST-2026-00001").unwrap().is_none());
        assert_eq!(store.next_id(2026).unwrap(), "TST-2026-00002");
        assert_eq!(store.next_id(2027).unwrap(), "TST-2027-00001");
        assert!(store.reserve_version("TST-2026-00001", 1).is_err());
        // A version without a manifest was never issued.
        let versions = store.versions("TST-2026-00001").unwrap();
        assert_eq!(versions.len(), 1);
        assert!(versions[0].manifest.is_none());
        assert!(store.current("TST-2026-00001").is_err());
        assert!(store.versions("TST-2026-00009").is_err());
    }
}
