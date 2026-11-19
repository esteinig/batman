// SPDX-License-Identifier: AGPL-3.0-or-later
// Sections of the CNS methylation report (plan §4.4), dispatched by the registry in the model.

#import "/lib/callbox.typ": callbox
#import "/lib/charts.typ": chart, mgmt-gauge, mgmt-lollipop, cnv-chart
#import "/lib/tables.typ": classifier-table, top5-table, pairs, files, head, plain

#let title(s) = heading(level: 1)[#s.number #h(4pt) #s.title]

#let notes(d) = if d.report.status == "draft" and d.notes.len() > 0 {
  block(
    width: 100%,
    inset: 6pt,
    stroke: (paint: black, thickness: 0.8pt, dash: "dotted"),
  )[
    #text(size: 8.5pt, weight: "bold")[Notes for the reviewer (draft only)]
    #set text(size: 8pt)
    #list(..d.notes)
  ]
}

#let signatures(d) = grid(
  columns: (auto, 1fr),
  column-gutter: 8pt,
  row-gutter: 4pt,
  ..d.signatures.map(s => (text(weight: "bold", s.role), s.text.split("\n").join(linebreak()))).flatten(),
)

#let summary(d, meta, s) = {
  title(s)
  if d.amendment != none {
    block(
      width: 100%,
      inset: 6pt,
      stroke: 1.4pt + black,
      text(size: 9pt, weight: "bold", d.amendment),
    )
  }
  if d.integrated != none {
    block(
      width: 100%,
      inset: 6pt,
      stroke: if d.integrated.complete { 1.4pt + black } else { (paint: luma(110), thickness: 1pt, dash: "dashed") },
    )[
      #text(size: 8pt, weight: "bold")[INTEGRATED DIAGNOSIS (WHO CNS5, layered)]
      #v(-2pt)
      #grid(
        columns: (auto, 1fr),
        column-gutter: 8pt,
        row-gutter: 4pt,
        ..d.integrated.rows.enumerate().map(((i, r)) => (
          text(weight: "bold", r.at(0)),
          if i == 0 { text(size: 10pt, weight: "bold", r.at(1)) } else { r.at(1) },
        )).flatten(),
      )
    ]
  }
  callbox(d.headline, d.timing, d.report.caution)
  v(4pt)
  if d.molecular != none {
    table(
      columns: (auto, 1fr),
      ..plain,
      head[Molecular finding (section 3)][Result],
      ..d.molecular.summary.map(r => (text(weight: "bold", r.at(0)), r.at(1))).flatten(),
    )
    if d.agreement_line != "" { text(size: 8pt, d.agreement_line) }
    v(2pt)
  }
  classifier-table(d.classifiers)
  v(2pt)
  chart(d.charts.overview, height: 36mm)
  v(2pt)
  grid(
    columns: (1fr, 1.3fr),
    column-gutter: 14pt,
    grid(
      columns: (auto, 1fr),
      column-gutter: 8pt,
      row-gutter: 4pt,
      text(weight: "bold")[Clinical details],
      if d.clinical_details != "" { d.clinical_details } else [None given],
      text(weight: "bold")[Comment],
      d.comment,
    ),
    signatures(d),
  )
  v(4pt)
  notes(d)
}

#let classification(d, meta, s) = {
  pagebreak(weak: true)
  title(s)
  for c in d.classifiers {
    block(breakable: false)[
      #heading(level: 2, c.name)
      #grid(
        columns: (1fr, 1fr),
        column-gutter: 12pt,
        pairs((
          ("Result", c.status),
          ("Top class (ROBIN label)", c.raw_label),
          ("Harmonised (CNS5)", [#c.call \ #c.family]),
          ("Score (0–100)", c.score),
          ("Tier", c.tier),
        )),
        pairs((
          ("CpG sites", c.cpgs),
          ("Data gate", c.gate),
          ("Stability", c.stable),
          ("First reportable", c.first_reportable),
          ("Latest update", c.updated),
        )),
      )
      #v(2pt)
      #if c.top5.len() > 0 { top5-table(c.top5) }
      #chart(c.trend, height: 36mm)
    ]
  }
  chart(d.charts.depth, height: 36mm)
}

#let molecular(d, meta, s) = {
  if s.inclusion == "gated" or d.molecular == none {
    title(s)
    block(
      width: 100%,
      inset: 6pt,
      stroke: (paint: luma(110), thickness: 0.8pt, dash: "dashed"),
      if s.inclusion == "gated" { s.note } else [MGMT, copy number, fusion and coverage results are not in the snapshot.],
    )
    return
  }
  let m = d.molecular
  pagebreak(weak: true)
  title(s)
  block(breakable: false)[
    #heading(level: 2)[MGMT promoter methylation: #m.mgmt.status]
    #if m.mgmt.gauge != none { mgmt-gauge(m.mgmt.gauge) }
    #if m.mgmt.rows.len() > 0 { pairs(m.mgmt.rows) }
  ]
  if m.mgmt.lollipop != none {
    let l = m.mgmt.lollipop
    block(breakable: false)[
      #heading(level: 3)[Promoter CpG island by CpG and strand]
      #mgmt-lollipop(l)
      #table(
        columns: (1fr, 1fr, 1fr),
        ..plain,
        head[Part of the window][\+ strand][− strand],
        ..l.rows.flatten(),
      )
      #if l.sites.len() > 0 {
        table(
          columns: (1fr, 1fr, 1fr),
          ..plain,
          head[Numbered CpG][\+ strand][− strand],
          ..l.sites.map(s => ([#s.at(0) at #s.at(1)], s.at(2), s.at(3))).flatten(),
        )
      }
    ]
  }
  heading(level: 2)[Copy number]
  block(breakable: false)[
    #text(weight: "bold")[Arm-level changes:] #m.cnv.events
    #if m.cnv.signatures.len() > 0 [ \ #text(weight: "bold")[Findings:] #m.cnv.signatures.join("; ")]
    #if m.cnv.chart != none { cnv-chart(m.cnv.chart) }
  ]
  if m.cnv.genes.len() > 0 {
    table(
      columns: (auto, 1fr, auto, auto),
      ..plain,
      head[Gene][Position (panel BED)][Median][Call],
      ..m.cnv.genes.flatten(),
    )
  }
  if m.cnv.rows.len() > 0 { pairs(m.cnv.rows) }
  if m.cnv.review != "" { text(size: 8pt, m.cnv.review) }
  heading(level: 2)[Fusions]
  [#m.fusions.summary]
  if m.fusions.rows.len() > 0 {
    table(
      columns: (auto, auto, 1fr),
      ..plain,
      head[Fusion][Reads][Aligned spans],
      ..m.fusions.rows.flatten(),
    )
  }
  set text(size: 8pt)
  list(..m.fusions.notes)
  set text(size: 9pt)
  heading(level: 2)[Target coverage]
  pairs(m.coverage.rows)
  if m.coverage.low.len() > 0 {
    table(
      columns: (1fr, auto),
      ..plain,
      head[Target below the minimum depth][Mean depth],
      ..m.coverage.low.flatten(),
    )
  }
  heading(level: 2)[ROBIN version and model assets]
  pairs(m.robin)
  if m.excluded.len() > 0 {
    text(size: 8pt, weight: "bold")[Not used (written after the cut-off):]
    list(..m.excluded)
  }
}

#let quality(d, meta, s) = {
  title(s)
  pairs((
    ("ROBIN sample", d.run.sample_id),
    ("Panel", d.run.panel),
    ("Sequencing start(s)", d.run.starts.join("; ")),
    ("T0", [#d.timing.t0 (#d.timing.t0_source)]),
    ("Data cut-off", d.timing.cutoff),
    ("Classifier updates used", d.run.updates.join("; ")),
    ("Specimen", [#d.specimen.id · #d.specimen.kind, #d.specimen.site]),
    ..if d.run.qc.len() > 0 { d.run.qc.map(r => (r.at(0), r.at(1))) } else {
      (("Sequencing quality metrics", [Not available at the cut-off; see the ROBIN run report.]),)
    },
  ))
}

#let method(d, meta, s) = {
  title(s)
  heading(level: 2)[Method]
  d.assay.method
  heading(level: 2)[Intended use]
  d.assay.intended_use
  heading(level: 2)[Decision values in force]
  pairs((
    ("Rules version", d.method.rules_version),
    ("Approval", d.method.approval),
    ("Automated tiering", d.method.auto_tier),
    ("Integration", d.method.integration),
  ))
  v(2pt)
  table(
    columns: (auto, auto, auto, auto, 1fr),
    ..plain,
    head[Classifier][High at or above][Medium at or above][Minimum CpG sites][Stability],
    ..d.method.thresholds.map(t => (t.name, t.high, t.medium, t.min_cpgs, t.stability)).flatten(),
  )
  heading(level: 2)[Limitations]
  list(..d.assay.limitations)
}

#let history(d, meta, s) = {
  title(s)
  heading(level: 2)[Time points]
  table(
    columns: (auto, 1fr, auto),
    ..plain,
    head[Time point][Result][Snapshot],
    ..d.ladder
      .map(l => (
        [#l.timepoint#if l.current [ (this report)]],
        l.result,
        text(font: d.style.fonts.mono, size: 7pt, l.snapshot_id),
      ))
      .flatten(),
  )
  if d.report.kind == "final" {
    heading(level: 2)[Agreement with earlier reports]
    [#d.agreement_note]
    if d.agreement.len() > 0 {
      table(
        columns: (auto, auto, 1fr, 1fr),
        ..plain,
        head[Report][Time point][Reported][Final report],
        ..d.agreement.map(a => (
          a.report,
          a.timepoint,
          a.reported,
          if a.differs { text(weight: "bold", a.agreement) } else { a.agreement },
        )).flatten(),
      )
    }
  }
  heading(level: 2)[Issued versions]
  if d.versions.len() == 0 [None: this is a draft for review.] else {
    table(
      columns: (auto, auto, auto, 1fr, 1fr),
      ..plain,
      head[Version][Status][Authorised][By][Reason],
      ..d.versions.map(v => (v.version, v.status, v.issued, v.by, v.reason)).flatten(),
    )
  }
}

#let provenance(d, meta, s) = {
  pagebreak(weak: true)
  title(s)
  let mono = d.style.fonts.mono
  heading(level: 2)[batman]
  pairs(
    d.provenance.batman + (("report model SHA-256", meta.model_sha256),),
    mono: true,
    font: mono,
  )
  heading(level: 2)[Configuration and request]
  files(d.provenance.config, mono)
  heading(level: 2)[Panel]
  pairs(d.provenance.panel, mono: true, font: mono)
  heading(level: 2)[Snapshot]
  pairs(d.provenance.snapshot, mono: true, font: mono)
  heading(level: 2)[ROBIN inputs]
  files(d.provenance.inputs, mono)
  heading(level: 2)[Fonts and logo]
  files(d.provenance.fonts, mono)
  text(size: 7.5pt)[The SHA-256 of this PDF is recorded outside it, in the report manifest.]
}

#let glossary(d, meta, s) = {
  title(s)
  set text(size: 8.5pt)
  terms(
    terms.item[Score][Classifier output for a class on a 0–100 scale. Sturgeon, NanoDX and PanNanoDX report 0–1 and are multiplied by 100; the random forest reports 0–100.],
    terms.item[Tier][High or medium when the top score is at or above the classifier's threshold in section 5, otherwise low.],
    terms.item[Data gate][Minimum number of CpG sites a classifier must have used for its result to count.],
    terms.item[Stable][The top class has been the same for at least the required number of updates and minutes.],
    terms.item[Concordant][Enough contributing classifiers are high and stable in one class and none in another.],
    terms.item[T0][Start of sequencing. Time points are measured from T0; the data cut-off is T0 plus the time point.],
    terms.item[CNS5][WHO Classification of Tumours of the Central Nervous System, 5th edition (2021).],
    terms.item[ROBIN][Real-time analysis software that runs the classifiers during nanopore sequencing.],
  )
}

#let section(d, meta, s) = {
  if s.id == "summary" { summary(d, meta, s) }
  else if s.id == "classification" { classification(d, meta, s) }
  else if s.id == "molecular" { molecular(d, meta, s) }
  else if s.id == "quality" { quality(d, meta, s) }
  else if s.id == "method" { method(d, meta, s) }
  else if s.id == "history" { history(d, meta, s) }
  else if s.id == "provenance" { provenance(d, meta, s) }
  else if s.id == "glossary" { glossary(d, meta, s) }
  else { panic("unknown section " + s.id) }
}
