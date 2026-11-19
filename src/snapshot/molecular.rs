// SPDX-License-Identifier: AGPL-3.0-or-later
//! Freezing MGMT, copy number, fusion and coverage results at a time point.
//!
//! ROBIN rewrites these files as it analyses more data and keeps only its latest result, so a
//! result can be taken as the one at the cut-off only by when it was written: no later than the
//! cut-off plus `[final] settle_minutes`. Later results are excluded and say so.

use jiff::{SignedDuration, Timestamp};

use crate::ingest::robin::RobinSample;
use crate::ingest::robin::export::{
    CNV_FILES, CnvExport, ExportSource, FUSION_FILES, exporter_sha256,
};
use crate::ingest::robin::mgmt::{MgmtFile, MgmtSites};
use crate::ingest::robin::panel::PanelCheck;
use crate::model::provenance::InputFile;
use crate::model::rules::{MgmtRules, Rules};
use crate::model::snapshot::{
    ArmValues, CnvSnapshot, FusionSnapshot, GeneValues, GenomeCoverage, MolecularSnapshot,
    RobinSnapshot, TargetCoverage,
};

/// The molecular results of `sample` at `cutoff`; `None` if the sample has none of the files.
///
/// Implements: SRS-SNP-006
#[must_use]
pub fn freeze(
    sample: &RobinSample,
    rules: &Rules,
    panel: &PanelCheck,
    cutoff: Timestamp,
) -> Option<MolecularSnapshot> {
    if sample.mgmt.is_empty()
        && sample.targets.is_none()
        && sample.genome.is_none()
        && sample.export.is_none()
    {
        return None;
    }
    let settle_minutes = rules.final_.as_ref().map_or(0, |f| f.settle_minutes);
    let window_end = cutoff
        .saturating_add(SignedDuration::from_mins(i64::from(settle_minutes)))
        .unwrap_or(Timestamp::MAX);
    let late = |t: Timestamp| t > window_end;
    let mut excluded = Vec::new();

    let in_window: Vec<_> = sample
        .mgmt
        .iter()
        .filter(|m| !late(m.source.modified))
        .collect();
    let later = sample.mgmt.len() - in_window.len();
    if later > 0 {
        excluded.push(format!(
            "MGMT: {later} result file{} written after {window_end}",
            if later == 1 { "" } else { "s" }
        ));
    }
    let mgmt = in_window
        .iter()
        .max_by_key(|m| (m.source.modified, m.number.is_none(), m.number))
        .map(|m| with_pileup(m, rules, window_end, &mut excluded));

    let targets = sample
        .targets
        .as_ref()
        .filter(|t| on_time("target coverage", &t.source, window_end, &mut excluded))
        .map(|t| TargetCoverage {
            source: t.source.clone(),
            rows: t.rows.clone(),
        });
    let genome = sample
        .genome
        .as_ref()
        .filter(|g| on_time("genome coverage", &g.source, window_end, &mut excluded))
        .map(|g| GenomeCoverage {
            source: g.source.clone(),
            rows: g.rows.clone(),
        });

    let (mut cnv, mut fusions, mut robin, mut export) = (None, None, None, None);
    if let Some(loaded) = &sample.export {
        let e = &loaded.export;
        export = Some(loaded.source.clone());
        robin = Some(RobinSnapshot {
            version: e.robin.version.clone(),
            exporter_version: e.exporter_version.clone(),
            exporter_sha256: e.exporter_sha256.clone(),
            exporter_matches: e.exporter_sha256.eq_ignore_ascii_case(&exporter_sha256()),
            python: e.python.clone(),
            exported_at: e.exported_at,
            assets: e.robin.assets.clone(),
        });
        if let Some(c) = &e.cnv {
            let sources = named(&e.sources, &CNV_FILES);
            match sources.iter().find(|s| late(s.modified)) {
                Some(s) => excluded.push(format!(
                    "copy number: {} written {}, after {window_end}",
                    s.name, s.modified
                )),
                None => cnv = Some(cnv_values(c, rules, panel, &e.sources)),
            }
        }
        if let Some(f) = &e.fusions {
            let sources = named(&e.sources, &FUSION_FILES);
            match sources.iter().find(|s| late(s.modified)) {
                Some(s) => excluded.push(format!(
                    "fusions: {} written {}, after {window_end}",
                    s.name, s.modified
                )),
                None => {
                    fusions = Some(FusionSnapshot {
                        method: f.method.clone(),
                        panel: f.panel.clone(),
                        genome_wide: f.genome_wide.clone(),
                        sources: sources.iter().map(|s| s.input_file()).collect(),
                    });
                }
            }
        }
    }
    Some(MolecularSnapshot {
        settle_minutes,
        window_end,
        mgmt,
        mgmt_analyses: u32::try_from(in_window.len()).unwrap_or(u32::MAX),
        targets,
        genome,
        cnv,
        fusions,
        robin,
        export,
        excluded,
    })
}

/// `m` with its per-cytosine pileup cut to the `[mgmt] region`: dropped without a region, and
/// left out (and listed) when it was written after `window_end`.
///
/// Implements: SRS-SNP-006, SRS-ING-008
fn with_pileup(
    m: &MgmtFile,
    rules: &Rules,
    window_end: Timestamp,
    excluded: &mut Vec<String>,
) -> MgmtFile {
    let mut m = m.clone();
    let region = rules.mgmt.as_ref().and_then(MgmtRules::window);
    m.pileup = match (m.pileup.take(), region) {
        (Some(p), Some(r)) if on_time("MGMT pileup", &p.source, window_end, excluded) => {
            Some(MgmtSites {
                rows: p
                    .rows
                    .into_iter()
                    .filter(|x| x.chrom == r.chrom && r.contains(x.pos))
                    .collect(),
                source: p.source,
            })
        }
        _ => None,
    };
    m
}

/// Whether `source` was written by `window_end`; if not, says so in `excluded`.
fn on_time(
    what: &str,
    source: &InputFile,
    window_end: Timestamp,
    excluded: &mut Vec<String>,
) -> bool {
    if source.modified > window_end {
        excluded.push(format!(
            "{what}: {} written {}, after {window_end}",
            file_name(&source.path),
            source.modified
        ));
        false
    } else {
        true
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn named<'a>(sources: &'a [ExportSource], names: &[&str]) -> Vec<&'a ExportSource> {
    sources
        .iter()
        .filter(|s| names.iter().any(|n| s.name.eq_ignore_ascii_case(n)))
        .collect()
}

/// Bins `[first, last)` of a chromosome track, clamped to its length.
fn bins(track: Option<&Vec<Option<f64>>>, first: u64, last: u64) -> Vec<Option<f64>> {
    let Some(track) = track else {
        return Vec::new();
    };
    let len = track.len();
    let first = usize::try_from(first).unwrap_or(len).min(len);
    let last = usize::try_from(last).unwrap_or(len).min(len);
    track
        .get(first..last)
        .map(<[_]>::to_vec)
        .unwrap_or_default()
}

/// Splits ROBIN's track into arms (a bin belongs to the arm its start lies in) and takes the
/// bins overlapping each gene of `[cnv] genes` at its panel BED position.
fn cnv_values(
    c: &CnvExport,
    rules: &Rules,
    panel: &PanelCheck,
    all_sources: &[ExportSource],
) -> CnvSnapshot {
    let bw = c.bin_width;
    let arms = c
        .arms
        .iter()
        .map(|a| ArmValues {
            chrom: a.chrom.clone(),
            arm: a.arm.clone(),
            start: a.start,
            end: a.end,
            values: bins(
                c.chromosomes.get(&a.chrom),
                a.start.div_ceil(bw),
                a.end.div_ceil(bw),
            ),
        })
        .collect();
    let genes = rules
        .cnv
        .as_ref()
        .map(|r| r.genes.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|g| {
            let span = panel.gene_span(g);
            let values = span.as_ref().map_or_else(Vec::new, |(chrom, s, e)| {
                bins(
                    c.chromosomes.get(chrom),
                    s / bw,
                    e.saturating_sub(1) / bw + 1,
                )
            });
            GeneValues {
                gene: g.clone(),
                span,
                values,
            }
        })
        .collect();
    let mut wanted: Vec<&str> = CNV_FILES.to_vec();
    let cytoband: Vec<&str> = all_sources
        .iter()
        .filter(|s| s.name.to_ascii_lowercase().starts_with("cytoband"))
        .map(|s| s.name.as_str())
        .collect();
    wanted.extend(cytoband);
    CnvSnapshot {
        bin_width: bw,
        variance: c.variance,
        sex_estimate: c.sex_estimate.clone(),
        arms,
        genes,
        sources: named(all_sources, &wanted)
            .iter()
            .map(|s| s.input_file())
            .collect(),
    }
}
