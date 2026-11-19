// SPDX-License-Identifier: AGPL-3.0-or-later
//! Chart data: series reduced to at most [`MAX_POINTS`] points and axis ticks, computed here so
//! the templates only draw.

use jiff::Timestamp;
use serde::Serialize;

use crate::model::ClassifierId;
use crate::model::snapshot::{ClassifierSnapshot, SeriesPoint};

/// Most points drawn per series.
pub const MAX_POINTS: usize = 200;

/// Colour-blind-safe colours (Okabe–Ito) and dash patterns per classifier, so a series can be
/// told apart in greyscale by its line style and label.
const STYLES: [(ClassifierId, &str, &str); 4] = [
    (ClassifierId::Sturgeon, "#0072B2", "solid"),
    (ClassifierId::Nanodx, "#D55E00", "dashed"),
    (ClassifierId::Pannanodx, "#009E73", "dotted"),
    (ClassifierId::RandomForest, "#CC79A7", "dash-dotted"),
];

/// Colours of the class lines in a classifier's detail chart, with their dash patterns.
const CLASS_STYLES: [(&str, &str); 3] = [
    ("#000000", "solid"),
    ("#E69F00", "dashed"),
    ("#56B4E9", "dotted"),
];

/// One line in a chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Series {
    /// Legend text.
    pub name: String,
    /// Line colour.
    pub color: String,
    /// Typst dash pattern.
    pub dash: String,
    /// `[minutes since T0, value]`, oldest first.
    pub points: Vec<[f64; 2]>,
}

/// A labelled axis position.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tick {
    /// Value on the axis.
    pub value: f64,
    /// Label.
    pub label: String,
}

/// A dashed reference line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Threshold {
    /// Value on the y axis.
    pub value: f64,
    /// Label printed beside the line.
    pub label: String,
}

/// A line chart over time since T0.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chart {
    /// Title.
    pub title: String,
    /// Description for screen readers (PDF/UA).
    pub alt: String,
    /// Right end of the x axis in minutes (the report time point).
    pub x_max: f64,
    /// Top of the y axis.
    pub y_max: f64,
    /// Y axis label.
    pub y_label: String,
    /// X ticks.
    pub x_ticks: Vec<Tick>,
    /// Y ticks.
    pub y_ticks: Vec<Tick>,
    /// Reference lines.
    pub thresholds: Vec<Threshold>,
    /// Lines.
    pub series: Vec<Series>,
}

/// Keeps at most `max` points, evenly spaced by index, always including the first and the last.
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn downsample(points: &[[f64; 2]], max: usize) -> Vec<[f64; 2]> {
    if points.len() <= max || max < 2 {
        return points.to_vec();
    }
    let last = points.len() - 1;
    (0..max).map(|i| points[i * last / (max - 1)]).collect()
}

fn minutes_since(t0: Timestamp, t: Timestamp) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "seconds in a run fit in f64")]
    let secs = t.duration_since(t0).as_secs() as f64;
    secs / 60.0
}

/// X ticks every 5 min to 6 h, at most 8 of them, ending at `x_max`.
fn x_ticks(x_max: f64) -> Vec<Tick> {
    let step = [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 180.0, 240.0, 360.0]
        .into_iter()
        .find(|s| x_max / s <= 8.0)
        .unwrap_or(720.0);
    let mut out = Vec::new();
    let mut v = 0.0;
    while v <= x_max + 1e-9 {
        out.push(Tick {
            value: v,
            label: minutes_label(v),
        });
        v += step;
    }
    out
}

/// `0`, `30m`, `1h`, `1h30m`.
#[must_use]
pub fn minutes_label(minutes: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "tick values are whole, non-negative minutes"
    )]
    let m = minutes.round() as u64;
    match (m / 60, m % 60) {
        (0, 0) => "0".into(),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m}m"),
    }
}

fn pct_ticks() -> Vec<Tick> {
    [0.0, 25.0, 50.0, 75.0, 100.0]
        .into_iter()
        .map(|v| Tick {
            value: v,
            label: format!("{v:.0}"),
        })
        .collect()
}

fn style(id: ClassifierId) -> (&'static str, &'static str) {
    STYLES
        .iter()
        .find(|(c, _, _)| *c == id)
        .map_or(("#000000", "solid"), |(_, colour, dash)| (*colour, *dash))
}

fn top_score(p: &SeriesPoint) -> Option<f64> {
    p.top.first().map(|c| c.pct)
}

/// Top-class score of every classifier over time (page 1).
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn overview<'a>(
    t0: Timestamp,
    x_max: f64,
    classifiers: impl IntoIterator<Item = (ClassifierId, &'a ClassifierSnapshot)>,
) -> Chart {
    let series = classifiers
        .into_iter()
        .filter(|(_, c)| !c.series.is_empty())
        .map(|(id, c)| {
            let (color, dash) = style(id);
            let points: Vec<[f64; 2]> = c
                .series
                .iter()
                .filter_map(|p| top_score(p).map(|s| [minutes_since(t0, p.time), s]))
                .collect();
            Series {
                name: id.display_name().into(),
                color: color.into(),
                dash: dash.into(),
                points: downsample(&points, MAX_POINTS),
            }
        })
        .collect::<Vec<_>>();
    Chart {
        title: "Top-class score over time".into(),
        alt: format!(
            "Line chart of the top-class score (0 to 100) of {} over the {} since sequencing start.",
            series
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            minutes_label(x_max)
        ),
        x_max,
        y_max: 100.0,
        y_label: "Score".into(),
        x_ticks: x_ticks(x_max),
        y_ticks: pct_ticks(),
        thresholds: Vec::new(),
        series,
    }
}

/// Score over time of the classes in a classifier's latest top three (section 2), with its tier
/// thresholds. A class outside the top five at an update has no point at that update.
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn classifier_trend(
    id: ClassifierId,
    snapshot: &ClassifierSnapshot,
    t0: Timestamp,
    x_max: f64,
    thresholds: (f64, f64),
    display: impl Fn(&str) -> String,
) -> Chart {
    let latest: Vec<String> = snapshot
        .series
        .last()
        .map(|p| p.top.iter().take(3).map(|c| c.label.clone()).collect())
        .unwrap_or_default();
    let series = latest
        .iter()
        .zip(CLASS_STYLES)
        .map(|(label, (color, dash))| {
            let points: Vec<[f64; 2]> = snapshot
                .series
                .iter()
                .filter_map(|p| {
                    p.top
                        .iter()
                        .find(|c| &c.label == label)
                        .map(|c| [minutes_since(t0, p.time), c.pct])
                })
                .collect();
            Series {
                name: display(label),
                color: color.into(),
                dash: dash.into(),
                points: downsample(&points, MAX_POINTS),
            }
        })
        .collect::<Vec<_>>();
    Chart {
        title: format!("{}: score of the current top classes", id.display_name()),
        alt: format!(
            "Line chart of the {} scores of {} over time, with dashed lines at the high ({:.0}) and medium ({:.0}) thresholds.",
            id.display_name(),
            if series.is_empty() {
                "no class".to_owned()
            } else {
                series
                    .iter()
                    .map(|s| s.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            thresholds.0,
            thresholds.1
        ),
        x_max,
        y_max: 100.0,
        y_label: "Score".into(),
        x_ticks: x_ticks(x_max),
        y_ticks: pct_ticks(),
        thresholds: vec![
            Threshold {
                value: thresholds.0,
                label: format!("high {:.0}", thresholds.0),
            },
            Threshold {
                value: thresholds.1,
                label: format!("medium {:.0}", thresholds.1),
            },
        ],
        series,
    }
}

/// CpG sites used over time per classifier, with the lowest data gate (section 2).
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn data_depth<'a>(
    t0: Timestamp,
    x_max: f64,
    classifiers: impl IntoIterator<Item = (ClassifierId, &'a ClassifierSnapshot, u64)>,
) -> Chart {
    let mut series = Vec::new();
    let mut gates = Vec::new();
    let mut y_max: f64 = 0.0;
    for (id, c, gate) in classifiers {
        #[expect(clippy::cast_precision_loss, reason = "CpG counts fit in f64")]
        let points: Vec<[f64; 2]> = c
            .series
            .iter()
            .filter_map(|p| {
                p.number_probes
                    .map(|n| [minutes_since(t0, p.time), n as f64])
            })
            .collect();
        if points.is_empty() {
            continue;
        }
        if gate > 0 {
            gates.push(gate);
        }
        y_max = points.iter().map(|p| p[1]).fold(y_max, f64::max);
        let (color, dash) = style(id);
        series.push(Series {
            name: id.display_name().into(),
            color: color.into(),
            dash: dash.into(),
            points: downsample(&points, MAX_POINTS),
        });
    }
    #[expect(clippy::cast_precision_loss, reason = "CpG counts fit in f64")]
    let thresholds: Vec<Threshold> = gates
        .iter()
        .min()
        .map(|g| Threshold {
            value: *g as f64,
            label: format!("gate {}", thousands(*g)),
        })
        .into_iter()
        .collect();
    y_max = thresholds.iter().map(|t| t.value).fold(y_max, f64::max);
    let y_max = nice_ceiling(y_max);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "tick values are non-negative CpG counts"
    )]
    let y_ticks = (0..=4)
        .map(|i| {
            let v = y_max * f64::from(i) / 4.0;
            Tick {
                value: v,
                label: thousands(v.round() as u64),
            }
        })
        .collect();
    Chart {
        title: "CpG sites used over time".into(),
        alt: "Line chart of the number of CpG sites each classifier used over time, with the data gate as a dashed line.".into(),
        x_max,
        y_max,
        y_label: "CpG sites".into(),
        x_ticks: x_ticks(x_max),
        y_ticks,
        thresholds,
        series,
    }
}

/// The smallest of 1, 2, 2.5 or 5 times a power of ten at or above `v` (at least 10).
fn nice_ceiling(v: f64) -> f64 {
    let v = v.max(10.0);
    let mag = 10f64.powf(v.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * mag)
        .find(|c| *c >= v)
        .unwrap_or(10.0 * mag)
}

/// `41208` → `41,208`.
#[must_use]
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{downsample, minutes_label, nice_ceiling, thousands, x_ticks};

    /// Verifies: SRS-RPT-006
    #[test]
    fn downsampling_keeps_ends_and_caps_points() {
        let points: Vec<[f64; 2]> = (0..1000).map(|i| [f64::from(i), 0.0]).collect();
        let out = downsample(&points, 200);
        assert_eq!(out.len(), 200);
        assert!(out[0][0].abs() < f64::EPSILON);
        assert!((out[199][0] - 999.0).abs() < f64::EPSILON);
        assert!(out.windows(2).all(|w| w[0][0] < w[1][0]));
        assert_eq!(downsample(&points[..10], 200).len(), 10);
    }

    /// Verifies: SRS-RPT-006
    #[test]
    fn axes_get_readable_ticks() {
        let ticks = x_ticks(120.0);
        assert_eq!(
            ticks.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(),
            [
                "0", "15m", "30m", "45m", "1h", "1h15m", "1h30m", "1h45m", "2h"
            ]
        );
        assert!(x_ticks(1440.0).len() <= 9);
        assert_eq!(minutes_label(90.0), "1h30m");
        assert!((nice_ceiling(41_208.0) - 50_000.0).abs() < 1e-9);
        assert_eq!(thousands(41_208), "41,208");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000_000), "1,000,000");
    }
}
