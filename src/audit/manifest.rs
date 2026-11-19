// SPDX-License-Identifier: AGPL-3.0-or-later
//! The manifest of a stored report version (`manifest.json`, schema `batman.manifest/1`) and
//! the record that marks a version superseded (`superseded.json`, `batman.superseded/1`).
//!
//! The manifest is written last, so a version without one was never issued. It holds the
//! SHA-256 of every stored file, of every configuration file and font used, of the template set
//! and of the batman executable, and the electronic authorisation bound to the PDF's hash
//! (decision D4).

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::model::lab::Staff;
use crate::report::status::{ReportKind, ReportStatus};

/// Manifest schema.
pub const MANIFEST_SCHEMA: &str = "batman.manifest/1";
/// Supersession record schema.
pub const SUPERSEDED_SCHEMA: &str = "batman.superseded/1";

/// File names inside a version directory.
pub mod names {
    /// The released PDF.
    pub const PDF: &str = "report.pdf";
    /// The report model it was typeset from.
    pub const MODEL: &str = "model.json";
    /// The snapshot.
    pub const SNAPSHOT: &str = "snapshot.json";
    /// The request.
    pub const REQUEST: &str = "request.json";
    /// The review.
    pub const REVIEW: &str = "review.toml";
    /// The manifest, written last.
    pub const MANIFEST: &str = "manifest.json";
    /// The supersession record, added when a newer version is issued.
    pub const SUPERSEDED: &str = "superseded.json";
    /// A copy of the PDF with the SUPERSEDED watermark.
    pub const SUPERSEDED_PDF: &str = "report-superseded.pdf";
}

/// `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Always [`MANIFEST_SCHEMA`].
    pub schema: String,
    /// Report ID.
    pub report_id: String,
    /// Version, from 1.
    pub version: u32,
    /// Report kind.
    pub kind: ReportKind,
    /// Status when issued (`issued` or `amended`).
    pub status: ReportStatus,
    /// Laboratory specimen number.
    pub specimen_id: String,
    /// ROBIN sample ID.
    pub sample_id: String,
    /// Snapshot ID.
    pub snapshot_id: String,
    /// Time point, ISO 8601.
    pub timepoint: String,
    /// Data cut-off.
    pub cutoff: Timestamp,
    /// Who reported.
    pub reported_by: Person,
    /// The electronic authorisation (decision D4).
    pub authorisation: Authorisation,
    /// The version this one replaces, for an amendment.
    pub amends: Option<Amends>,
    /// Files stored in the version directory (all but the manifest).
    pub files: Vec<StoredFile>,
    /// Configuration files and earlier snapshots used, where they were read.
    pub inputs: Vec<SourceFile>,
    /// Fonts and logo embedded in the PDF.
    pub assets: Vec<SourceFile>,
    /// SHA-256 of the embedded template set.
    pub templates_sha256: String,
    /// The batman build that issued the report.
    pub batman: Build,
}

/// A person on the roster, as recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    /// Operating system account.
    pub account: String,
    /// Name.
    pub name: String,
    /// Role.
    pub role: String,
    /// Professional registration.
    pub registration: String,
}

impl From<&Staff> for Person {
    fn from(s: &Staff) -> Self {
        Self {
            account: s.account.clone(),
            name: s.name.clone(),
            role: s.role.clone(),
            registration: s.registration.clone(),
        }
    }
}

impl Person {
    /// `Dr A Pathologist, Neuropathologist (MED0000000001)`.
    #[must_use]
    pub fn signature(&self) -> String {
        if self.registration.is_empty() {
            format!("{}, {}", self.name, self.role)
        } else {
            format!("{}, {} ({})", self.name, self.role, self.registration)
        }
    }
}

/// Who released which bytes, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Authorisation {
    /// The authoriser, read from the operating system account and the roster.
    pub by: Person,
    /// When.
    pub at: Timestamp,
    /// SHA-256 of `report.pdf`.
    pub pdf_sha256: String,
}

/// The version an amendment replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amends {
    /// Replaced version.
    pub version: u32,
    /// Reason for the amendment.
    pub reason: String,
}

/// A file in a version directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredFile {
    /// File name.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256.
    pub sha256: String,
}

/// A file read from outside the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFile {
    /// What it is.
    pub role: String,
    /// Where it was read.
    pub path: String,
    /// SHA-256.
    pub sha256: String,
}

/// The batman build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// `CARGO_PKG_VERSION`.
    pub version: String,
    /// Git commit, when recorded at build time.
    pub git_commit: Option<String>,
    /// Path of the executable.
    pub executable: String,
    /// SHA-256 of the executable.
    pub executable_sha256: String,
}

/// `superseded.json`: added to a version directory when a newer version is issued. The
/// version's own files are never changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Superseded {
    /// Always [`SUPERSEDED_SCHEMA`].
    pub schema: String,
    /// Report ID.
    pub report_id: String,
    /// The superseded version.
    pub version: u32,
    /// The version that replaces it.
    pub superseded_by: u32,
    /// Reason given for the amendment.
    pub reason: String,
    /// When.
    pub at: Timestamp,
    /// Who amended.
    pub by: Person,
    /// The watermarked copy, if it was written.
    pub copy: Option<StoredFile>,
}
