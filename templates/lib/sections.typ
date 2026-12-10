// SPDX-License-Identifier: AGPL-3.0-or-later
// Sections of the CNS methylation report (plan §4.4), dispatched by the registry in the model.

#import "/lib/callbox.typ": callbox
#import "/lib/charts.typ": chart, mgmt-gauge, mgmt-lollipop, cnv-chart, lineage-bars
#import "/lib/tables.typ": classifier-table, top5-table, pairs, files, head, plain

#let title(s) = heading(level: 1)[#s.number #h(4pt) #s.title]

// A numbered part of a section that starts its own page (3.1 Sturgeon, 4.2 Copy number).
#let part(s, n, name) = heading(level: 2)[#s.number.#n #h(4pt) #name]

// Section number of a section by id, for cross-references in the text.
#let number-of(d, id) = d.sections.find(x => x.id == id).number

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

// Sample and sequencing quality on page 1: two label-value pairs per row.
#let quality-block(d) = {
  let rows = (
    ("ROBIN sample", d.run.sample_id),
    ("Panel", d.run.panel),
    ("Sequencing start(s)", d.run.starts.join("; ")),
    ("T0", [#d.timing.t0 (#d.timing.t0_source)]),
    ("Data cut-off", d.timing.cutoff),
    ("Classifier updates", d.run.updates.join("; ")),
    ..if d.specimen.blast_pct != none { (("Blast percentage (request)", d.specimen.blast_pct),) } else { () },
    ..if d.run.qc.len() > 0 { d.run.qc.map(r => (r.at(0), r.at(1))) } else {
      (("Sequencing quality", [Not available at the cut-off; see the ROBIN run report.]),)
    },
  )
  let cells = rows.map(r => (text(weight: "bold", r.at(0)), r.at(1)))
  if calc.odd(cells.len()) { cells.push(([], [])) }
  table(
    columns: (auto, 1fr, auto, 1fr),
    ..plain,
    table.header(table.cell(colspan: 4, text(weight: "bold")[Sample and sequencing quality])),
    ..cells.flatten(),
  )
}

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
  if d.specimen.blast_caution != none {
    block(
      width: 100%,
      inset: 5pt,
      stroke: 1.2pt + black,
      text(size: 9pt, weight: "bold")[⚠ #d.specimen.blast_caution],
    )
  }
  v(4pt)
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
  classifier-table(d.classifiers.filter(c => c.counted), d.assay.classification)
  if d.classifiers.any(c => not c.counted) {
    text(size: 7.5pt)[Shown for information only and not counted towards the call: #d.classifiers.filter(c => not c.counted).map(c => c.name).join(", ") (section #number-of(d, "classification")).]
  }
  if d.molecular != none {
    v(2pt)
    table(
      columns: (auto, 1fr),
      ..plain,
      head[Molecular finding (section #number-of(d, "molecular"))][Result],
      ..d.molecular.summary.map(r => (text(weight: "bold", r.at(0)), r.at(1))).flatten(),
    )
    if d.agreement_line != "" { text(size: 8pt, d.agreement_line) }
  }
  v(2pt)
  quality-block(d)
  v(4pt)
  notes(d)
}

// Page 2: the methylation call over time and the CpG sites behind it, on one page.
#let timelines(d, meta, s) = {
  title(s)
  chart(d.charts.overview, height: 60mm)
  v(8pt)
  chart(d.charts.depth, height: 44mm)
}

// One page per classifier: its result, its top five classes and its own timeline.
#let classification(d, meta, s) = {
  title(s)
  for (i, c) in d.classifiers.enumerate() {
    if i > 0 { pagebreak(weak: true) }
    part(s, i + 1, if c.counted { c.name } else [#c.name (for information only)])
    if not c.counted {
      block(
        width: 100%,
        inset: 5pt,
        stroke: (paint: black, thickness: 0.8pt, dash: "dotted"),
        text(size: 8.5pt)[#text(weight: "bold")[For information only.] #c.name is not counted towards the #d.assay.classification call of this report and is not in the summary or the timeline of section #number-of(d, "timelines").],
      )
    }
    grid(
      columns: (1fr, 1fr),
      column-gutter: 12pt,
      pairs((
        ("Result", c.status),
        ([Top class (#c.label_source label)], c.raw_label),
        ([Harmonised (#d.assay.classification)], [#c.call \ #c.family]),
        ..if c.icc_term != "" { (("ICC", c.icc_term),) } else { () },
        ..if c.lineage != "" { (("Lineage", c.lineage),) } else { () },
        ("Score (0–100)", c.score),
        ("Tier", c.tier),
      )),
      {
        pairs((
          ("CpG sites", c.cpgs),
          ("Data gate", c.gate),
          ("Stability", c.stable),
          ("First reportable", c.first_reportable),
          ("Latest update", c.updated),
        ))
        if c.lineages != none {
          v(6pt)
          lineage-bars(c.lineages)
        }
      },
    )
    v(4pt)
    if c.top5.len() > 0 { top5-table(c.top5, c.label_source, d.assay.classification) }
    v(4pt)
    chart(c.trend, height: if c.lineages == none { 72mm } else if c.counted { 50mm } else { 42mm })
  }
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
  title(s)
  block(breakable: false)[
    #part(s, 1)[MGMT promoter methylation: #m.mgmt.status]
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
  pagebreak(weak: true)
  part(s, 2)[Copy number]
  block(breakable: false)[
    #text(weight: "bold")[Arm-level changes:] #m.cnv.events
    #if m.cnv.signatures.len() > 0 [ \ #text(weight: "bold")[Findings:] #m.cnv.signatures.join("; ")]
    #if m.cnv.chart != none { cnv-chart(m.cnv.chart) }
  ]
  if m.cnv.summary.len() > 0 {
    table(
      columns: (auto, 1fr),
      ..plain,
      head[Copy number summary][Value],
      ..m.cnv.summary.flatten(),
    )
  }
  if m.cnv.whole.len() > 0 {
    heading(level: 3)[Whole chromosome events]
    table(
      columns: (auto, auto, auto),
      ..plain,
      head[Chr][State][Mean CNV],
      ..m.cnv.whole.flatten(),
    )
  }
  if m.cnv.regions.len() > 0 {
    heading(level: 3)[Regional CNV events (panel genes)]
    table(
      columns: (auto, auto, auto, auto, auto, auto, auto, 1fr),
      ..plain,
      head[Chr][Region][Start (Mb)][End (Mb)][Length (Mb)][Mean CNV][State][Panel genes],
      ..m.cnv.regions.flatten(),
    )
  }
  if m.cnv.arms.len() > 0 {
    heading(level: 3)[Arm events (visual inspection)]
    table(
      columns: (auto, auto, auto, auto, auto),
      ..plain,
      head[Chr][Arm][State][Mean CNV][Proportion affected],
      ..m.cnv.arms.flatten(),
    )
  }
  if m.cnv.note != "" { text(size: 8pt, style: "italic", m.cnv.note) }
  heading(level: 3)[Genes with a high-level gain or deep loss]
  if m.cnv.genes.len() > 0 {
    table(
      columns: (auto, 1fr, auto, auto),
      ..plain,
      head[Gene][Position (panel BED)][CNV][Call],
      ..m.cnv.genes.flatten(),
    )
  }
  text(size: 8pt, m.cnv.genes_note)
  if m.cnv.rows.len() > 0 {
    set text(size: 7.5pt)
    pairs(m.cnv.rows)
  }
  if m.cnv.review != "" { text(size: 8pt, m.cnv.review) }
  pagebreak(weak: true)
  part(s, 3)[Fusions]
  [#m.fusions.summary]
  if m.fusions.rows.len() > 0 {
    table(
      columns: (auto, auto, 1fr),
      ..plain,
      head[Fusion][Reads][Aligned spans],
      ..m.fusions.rows.flatten(),
    )
  }
  {
    set text(size: 8pt)
    list(..m.fusions.notes)
  }
  heading(level: 3)[Genome-wide candidates outside the panel (not reported)]
  if m.fusions.genome_wide.len() > 0 {
    table(
      columns: (auto, auto, 1fr),
      ..plain,
      head[Fusion][Reads][Aligned spans],
      ..m.fusions.genome_wide.flatten(),
    )
  }
  text(size: 8pt, m.fusions.genome_wide_note)
  pagebreak(weak: true)
  part(s, 4)[Target coverage]
  pairs(m.coverage.rows)
  heading(level: 3)[Genes with higher or lower coverage than expected]
  if m.coverage.outliers.len() > 0 {
    table(
      columns: (auto, auto, auto, auto, 1fr, auto),
      ..plain,
      head[Gene][Chromosome][Mean depth][Chromosome median][Expected range][Coverage],
      ..m.coverage.outliers.flatten(),
    )
  } else [No target outside the expected range of its chromosome.]
  text(size: 8pt, m.coverage.outliers_note)
  if m.coverage.low.len() > 0 {
    table(
      columns: (1fr, auto),
      ..plain,
      head[Target below the minimum depth][Mean depth],
      ..m.coverage.low.flatten(),
    )
  }
  part(s, 5)[ROBIN version and model assets]
  pairs(m.robin)
  if m.excluded.len() > 0 {
    text(size: 8pt, weight: "bold")[Not used (written after the cut-off):]
    list(..m.excluded)
  }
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
  let marlin = d.classifiers.any(c => c.name == "MARLIN")
  terms(
    if d.assay.lineage {
      terms.item[Score][MARLIN output for a class on a 0–100 scale (MARLIN reports 0–1, multiplied by 100).]
    } else {
      terms.item[Score][Classifier output for a class on a 0–100 scale. Sturgeon, NanoDX and PanNanoDX report 0–1 and are multiplied by 100; the random forest reports 0–100.]
    },
    terms.item[Tier][High or medium when the top score is at or above the classifier's threshold in section #number-of(d, "method"), otherwise low.],
    terms.item[Data gate][Minimum number of CpG sites a classifier must have used for its result to count.],
    terms.item[Stable][The top class has been the same for at least the required number of updates and minutes.],
    if d.assay.single_evidence {
      terms.item[High confidence][The one counted classifier is high and stable in one class. With a single classifier there is no agreement between classifiers to report.]
    } else {
      terms.item[Concordant][Enough contributing classifiers are high and stable in one class and none in another.]
    },
    terms.item[T0][Start of sequencing. Time points are measured from T0; the data cut-off is T0 plus the time point.],
    terms.item[#d.assay.classification][#d.assay.classification_name],
    ..if d.assay.lineage {
      (
        terms.item[ICC][International Consensus Classification of Myeloid Neoplasms and Acute Leukemias (2022).],
        terms.item[Lineage][Myeloid, B-lymphoid, T-lymphoid or other lineage of a class, from the laboratory's label map.],
        terms.item[Blast percentage][Blasts in the specimen from morphology or flow cytometry, as given in the request. A low blast percentage can give a class resembling normal blood.],
      )
    } else { () },
    ..if not d.assay.lineage {
      (terms.item[ROBIN][Real-time analysis software that runs the classifiers during nanopore sequencing.],)
    } else { () },
    ..if marlin {
      (terms.item[MARLIN][Methylation classifier of acute leukaemia for nanopore sequencing (Nature Genetics, 2025). batman reads its scores in an assumed format until it is checked against MARLIN's own output.],)
    } else { () },
  )
}

// Every section after the summary starts a new page, so that page 1 is the result, its quality
// and its authorisation, page 2 the timelines, and each later section is found by its heading.
// Only a gated molecular section, a short statement, stays on the page before it (the
// timelines), so that each classifier still has a page of its own.
#let new-page(d, s) = {
  if s.id == "summary" { return false }
  not (s.id == "molecular" and (s.inclusion == "gated" or d.molecular == none))
}

#let section(d, meta, s) = {
  if new-page(d, s) { pagebreak(weak: true) }
  if s.id == "summary" { summary(d, meta, s) }
  else if s.id == "timelines" { timelines(d, meta, s) }
  else if s.id == "classification" { classification(d, meta, s) }
  else if s.id == "molecular" { molecular(d, meta, s) }
  else if s.id == "method" { method(d, meta, s) }
  else if s.id == "history" { history(d, meta, s) }
  else if s.id == "provenance" { provenance(d, meta, s) }
  else if s.id == "glossary" { glossary(d, meta, s) }
  else { panic("unknown section " + s.id) }
}
