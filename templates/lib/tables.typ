// SPDX-License-Identifier: AGPL-3.0-or-later
// Tables. Every table has a header row (PDF/UA) and wraps long text instead of truncating it.

#let head(..cells) = table.header(..cells.pos().map(c => text(weight: "bold", c)))

#let plain = (
  stroke: (x, y) => if y == 0 { (bottom: 0.6pt + black) } else { (bottom: 0.3pt + luma(200)) },
  inset: (x: 3pt, y: 3pt),
)

#let classifier-table(rows) = table(
  columns: (auto, 1fr, auto, auto, auto, auto),
  ..plain,
  head[Classifier][Call (CNS5 family)][Score][Tier][CpG sites][Stable],
  ..rows
    .map(r => (
      text(weight: "bold", r.name),
      [#r.call \ #text(size: 7.5pt)[#r.family]],
      r.score,
      r.tier,
      r.cpgs,
      r.stable,
    ))
    .flatten(),
)

#let top5-table(rows) = table(
  columns: (1fr, 1.6fr, auto),
  ..plain,
  head[ROBIN label][CNS5 (family)][Score],
  ..rows.map(r => (r.raw_label, r.mapped, r.score)).flatten(),
)

#let pairs(rows, mono: false, font: none) = table(
  columns: (auto, 1fr),
  ..plain,
  head[Item][Value],
  ..rows
    .map(r => (
      r.at(0),
      if mono { text(font: font, size: 7pt, r.at(1)) } else { r.at(1) },
    ))
    .flatten(),
)

#let files(rows, font) = table(
  columns: (auto, 1fr, auto),
  ..plain,
  head[File][Path and SHA-256][Bytes],
  ..rows
    .map(r => (
      r.role,
      [#text(font: font, size: 6.5pt, r.path) \ #text(font: font, size: 6.5pt, r.sha256)],
      r.size,
    ))
    .flatten(),
)

#let ladder(steps) = {
  set text(size: 8pt)
  let chips = steps.map(s => box(
    inset: 4pt,
    radius: 2pt,
    stroke: if s.current { 1.2pt + black } else { (paint: luma(90), thickness: 0.6pt, dash: "dashed") },
  )[
    #text(weight: "bold", s.timepoint)#if s.current [ (this report)] \
    #s.result
  ])
  chips.join(h(3pt) + sym.arrow.r + h(3pt))
}
