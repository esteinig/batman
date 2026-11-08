// SPDX-License-Identifier: AGPL-3.0-or-later
//! Provenance records: which files a snapshot or decision was built from.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// One input file as it was when batman read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputFile {
    /// Path as given on the command line or found in the sample directory.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// Last modification time.
    pub modified: Timestamp,
    /// SHA-256 of the content, lower-case hex.
    pub sha256: String,
}

/// Versions of the software that produced a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    /// batman version (`CARGO_PKG_VERSION`).
    pub batman: String,
}

impl Versions {
    /// The versions of this build.
    #[must_use]
    pub fn current() -> Self {
        Self {
            batman: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}
