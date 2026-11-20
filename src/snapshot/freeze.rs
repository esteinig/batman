// SPDX-License-Identifier: AGPL-3.0-or-later
//! Building, identifying and writing snapshots.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;

use crate::error::{Error, Result};
use crate::ingest::fsutil::{read_stable, sha256_hex, write_new_read_only};
use crate::ingest::robin::RobinSample;
use crate::ingest::robin::panel::PanelCheck;
use crate::model::ClassifierId;
use crate::model::provenance::Versions;
use crate::model::rules::{Loaded, Rules};
use crate::model::snapshot::{
    ClassifierSnapshot, ClassifierStatus, SCHEMA, Snapshot, SnapshotProvenance, T0Source,
};
use crate::snapshot::asof::as_of;
use crate::snapshot::timepoint::Timepoint;

/// What to freeze.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The ROBIN sample.
    pub sample: &'a RobinSample,
    /// Rules in force.
    pub rules: &'a Loaded<Rules>,
    /// The passed panel check.
    pub panel: &'a PanelCheck,
    /// Time point after T0.
    pub timepoint: Timepoint,
    /// T0 from the command line, overriding `master.csv`.
    pub t0: Option<Timestamp>,
    /// The current time; the cut-off must not be after it.
    pub now: Timestamp,
}

/// Builds the snapshot of `request.sample` at `request.timepoint`.
///
/// # Errors
///
/// [`Error::Argument`] if the cut-off lies after `now`: the run has not produced that time
/// point yet, and a snapshot of it would change as ROBIN keeps writing.
///
/// Implements: SRS-SNP-001, SRS-SNP-002, SRS-SNP-004
pub fn build(request: &Request<'_>) -> Result<Snapshot> {
    let sample = request.sample;
    let (t0, t0_source) = match request.t0 {
        Some(t0) => (t0, T0Source::CommandLine),
        None => (
            sample
                .run
                .t0()
                .ok_or_else(|| Error::format(&sample.dir, "no run_time"))?,
            T0Source::MasterCsv,
        ),
    };
    let cutoff = request.timepoint.cutoff(t0);
    if cutoff > request.now {
        return Err(Error::Argument {
            what: "time point",
            message: format!(
                "cut-off {cutoff} ({}) is in the future; wait until it has passed",
                request.timepoint.label()
            ),
        });
    }
    let classifiers: BTreeMap<ClassifierId, ClassifierSnapshot> = request
        .rules
        .value
        .classifier_ids()
        .into_iter()
        .map(|id| {
            let snap = sample.scores.get(&id).map_or_else(
                || ClassifierSnapshot::empty(ClassifierStatus::Missing),
                |series| as_of(series, cutoff),
            );
            (id, snap)
        })
        .collect();
    let mut snapshot = Snapshot {
        schema: SCHEMA.to_owned(),
        snapshot_id: String::new(),
        created_at: request.now,
        sample_id: sample.sample_id.clone(),
        t0,
        t0_source,
        timepoint: request.timepoint,
        cutoff,
        run: sample.run.clone(),
        panel: request.panel.clone(),
        classifiers,
        provenance: SnapshotProvenance {
            versions: Versions::current(),
            rules: request.rules.source.clone(),
            rules_version: request.rules.value.version.clone(),
            inputs: sample.inputs(),
        },
        molecular: crate::snapshot::molecular::freeze(
            sample,
            &request.rules.value,
            request.panel,
            cutoff,
        ),
    };
    snapshot.snapshot_id = content_id(&snapshot);
    Ok(snapshot)
}

/// The content ID of `snapshot`: `SNP-` and the first 16 hex digits of the SHA-256 of its JSON
/// with `snapshot_id` and `created_at` blanked.
///
/// Implements: SRS-SNP-004
#[must_use]
pub fn content_id(snapshot: &Snapshot) -> String {
    let mut blank = snapshot.clone();
    blank.snapshot_id = String::new();
    blank.created_at = Timestamp::UNIX_EPOCH;
    // Serialising plain data with string keys cannot fail.
    let bytes = serde_json::to_vec(&blank).unwrap_or_default();
    format!("SNP-{}", &sha256_hex(&bytes)[..16])
}

/// Writes `snapshot` as pretty JSON to a new, read-only file.
///
/// # Errors
///
/// [`Error::Exists`] if `path` exists; [`Error::Io`] if it cannot be written.
///
/// Implements: SRS-SNP-004
pub fn write(snapshot: &Snapshot, path: &Path) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|e| Error::format(path, format!("cannot serialise snapshot: {e}")))?;
    bytes.push(b'\n');
    write_new_read_only(path, &bytes)
}

/// Reads a snapshot and checks its schema and content ID.
///
/// # Errors
///
/// [`Error::Format`] if the file is not a `batman.snapshot/1` snapshot or its ID does not match
/// its content (it was edited).
///
/// Implements: SRS-SNP-004
pub fn read(path: &Path) -> Result<Snapshot> {
    let (bytes, _) = read_stable(path)?;
    let snapshot: Snapshot = serde_json::from_slice(&bytes)
        .map_err(|e| Error::format(path, format!("not a batman snapshot: {e}")))?;
    if snapshot.schema != SCHEMA {
        return Err(Error::format(
            path,
            format!("schema {:?} is not {SCHEMA:?}", snapshot.schema),
        ));
    }
    let expected = content_id(&snapshot);
    if snapshot.snapshot_id != expected {
        return Err(Error::format(
            path,
            format!(
                "snapshot ID {} does not match its content ({expected}); the file was changed",
                snapshot.snapshot_id
            ),
        ));
    }
    Ok(snapshot)
}
