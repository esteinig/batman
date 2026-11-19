// SPDX-License-Identifier: AGPL-3.0-or-later
// batman validation report: layout only. Every value comes from /data/report.json
// (batman.validation/1), built and formatted by batman; the template computes only positions.

#import "/lib/tables.typ": head, plain

#let d = json("/data/report.json")
#let meta = json("/data/meta.json")

#let rule = line(length: 100%, stroke: 0.5pt + luma(60))

#let header = {
  set text(size: 8pt)
  let lab = [
    #text(size: 10pt, weight: "bold", d.lab.name) \
    #d.lab.address#if d.lab.phone != "" [ · #d.lab.phone] \
    #d.lab.accreditation
  ]
  let left = if d.lab.logo != none {
    grid(columns: (auto, 1fr), gutter: 6pt, image(d.lab.logo, height: 12mm, alt: d.lab.logo_alt), lab)
  } else { lab }
  grid(
    columns: (1fr, auto),
    gutter: 8pt,
    left,
    align(right)[
      #box(stroke: 1pt + black, inset: (x: 5pt, y: 3pt), radius: 2pt, text(weight: "bold", size: 8.5pt)[VALIDATION]) \
      #v(1pt)
      #text(weight: "bold", d.id) \
      #d.title · #d.generated
    ],
  )
  v(-2pt)
  rule
}

#let footer = context {
  set text(size: 7pt)
  rule
  v(-4pt)
  grid(
    columns: (1fr, auto),
    [#d.id · #d.title · #d.generated],
    [Page #counter(page).display() of #counter(page).final().first()],
  )
  v(-4pt)
  [For the laboratory's validation file. Not a patient report.]
}

#set document(title: d.title + " · " + d.id, author: d.lab.name, keywords: (d.id, "validation"))
#set text(font: d.style.fonts.text, size: 9pt, lang: d.style.lang, region: d.style.region)
#set par(justify: false, leading: 0.55em)
#set page(
  paper: d.style.paper,
  margin: (x: 18mm, top: 36mm, bottom: 24mm),
  header-ascent: 5mm,
  footer-descent: 4mm,
  header: header,
  footer: footer,
)
#show heading: set text(font: d.style.fonts.heading)
#show heading.where(level: 1): it => {
  set text(size: 12pt, weight: "bold")
  block(above: 10pt, below: 6pt, it)
}
#show heading.where(level: 2): it => {
  set text(size: 10pt, weight: "bold")
  block(above: 8pt, below: 4pt, it)
}

// A table from batman's {header, rows}; `first` widens the first column, `size` the text.
#let data-table(t, first: auto, size: 8pt) = {
  set text(size: size)
  table(
    columns: (first,) + (auto,) * (t.header.len() - 1),
    ..plain,
    head(..t.header),
    ..t.rows.flatten(),
  )
}

#let pairs(rows) = table(
  columns: (auto, 1fr),
  ..plain,
  head[Item][Value],
  ..rows.flatten(),
)

// Call rate, family accuracy and wrong calls over equally spaced time points, 0–100 %.
#let series = (
  (key: "calls", name: "Call rate (of runs)", color: rgb("#0072B2"), dash: "solid"),
  (key: "accuracy", name: "Right family (of calls)", color: rgb("#009E73"), dash: "dashed"),
  (key: "wrong", name: "Wrong family (of runs)", color: rgb("#D55E00"), dash: "dotted"),
)

#let chart(points, height: 52mm) = layout(size => {
  let lm = 28pt
  let rm = 8pt
  let bm = 14pt
  let w = size.width - lm - rm
  let h = height - bm
  let k = calc.max(points.len(), 1)
  let x(i) = lm + w * (i + 0.5) / k
  let y(v) = h * (1 - v / 100)
  block(width: 100%, height: height, {
    for t in (0, 25, 50, 75, 100) {
      place(line(start: (lm, y(t)), end: (lm + w, y(t)), stroke: 0.3pt + luma(215)))
      place(dx: 0pt, dy: y(t) - 3.5pt, box(width: lm - 4pt, align(right, text(size: 6pt)[#t %])))
    }
    place(line(start: (lm, 0pt), end: (lm, h), stroke: 0.6pt))
    place(line(start: (lm, h), end: (lm + w, h), stroke: 0.6pt))
    for (i, p) in points.enumerate() {
      place(dx: x(i) - 18pt, dy: h + 3pt, box(width: 36pt, align(center, text(size: 6.5pt, p.label))))
    }
    for s in series {
      let pts = points.enumerate().filter(((i, p)) => p.at(s.key) != none).map(((i, p)) => (x(i), y(p.at(s.key))))
      let st = (paint: s.color, thickness: 1.2pt, dash: s.dash)
      if pts.len() > 1 {
        place(curve(stroke: st, curve.move(pts.first()), ..pts.slice(1).map(p => curve.line(p))))
      }
      for p in pts {
        place(dx: p.at(0) - 1.8pt, dy: p.at(1) - 1.8pt, circle(radius: 1.8pt, fill: s.color))
      }
    }
  })
})

#let legend = {
  set text(size: 7pt)
  for s in series {
    box(width: 16pt, height: 7pt, place(dy: 3.5pt, line(length: 16pt, stroke: (paint: s.color, thickness: 1.2pt, dash: s.dash))))
    h(3pt)
    s.name
    h(10pt)
  }
}

#let signoff(roles) = grid(
  columns: (1fr,) * roles.len(),
  column-gutter: 10pt,
  ..roles.map(r => block(width: 100%, inset: (top: 22pt))[
    #line(length: 100%, stroke: 0.5pt)
    #text(size: 7.5pt)[#r \ Name, signature, date]
  ]),
)

= 1 Summary

#pairs(d.summary)

#if d.notes.len() > 0 {
  block(width: 100%, inset: 6pt, stroke: 0.8pt + black, radius: 2pt)[
    #text(weight: "bold")[Read with these notes]
    #list(..d.notes)
  ]
}

== Integrated result by time point

#data-table(d.metrics)

#figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: d.chart_alt,
  block(width: 100%, breakable: false)[
    #set align(left)
    #chart(d.chart)
    #legend
  ],
)

== Acceptance

#if d.acceptance.len() > 0 [#list(..d.acceptance)]
#d.baseline_acceptance

= 2 Detail of the integrated result

#data-table(d.metrics_more, size: 7.5pt)

== Outcome by known family at the last time point

#data-table(d.by_family, first: 1fr, size: 7.5pt)

== Time to call

#data-table(d.time_to_call, first: 1fr)

= 3 Classifiers

#data-table(d.classifiers, first: 1fr, size: 7.5pt)

= 4 Wrong and discordant proposals

#if d.cases.rows.len() == 0 [
  None: no proposal named another family or type, and no classifiers were discordant.
] else [
  #data-table(d.cases, size: 7.5pt)
  #if d.cases_cut [Only the first rows are printed; every row is in runs.csv.]
]

= 5 MGMT promoter methylation

#d.mgmt_line
#if d.mgmt != none { data-table(d.mgmt) }

#if d.sweep != none [
  = 6 Threshold sweep

  #pairs(d.sweep.summary)
  #v(2pt)
  #text(size: 8pt, d.sweep.caption)
  #data-table(d.sweep.table, size: 6.5pt)
]

= #if d.sweep != none [7] else [6] Runs

#if d.excluded.rows.len() > 0 [
  == Left out
  #data-table(d.excluded, size: 7.5pt)
]

== Outcome of every run

#data-table(d.runs, size: 7pt)

= #if d.sweep != none [8] else [7] Method, inputs and sign-off

#for m in d.method [#par(m)]

#{
  set text(size: 7pt)
  table(
    columns: (auto, 1fr, auto),
    ..plain,
    head[File][Path and SHA-256][Bytes],
    ..d.inputs.map(r => (
      r.role,
      [#text(font: d.style.fonts.mono, size: 6.5pt, r.path) \ #text(font: d.style.fonts.mono, size: 6.5pt, r.sha256)],
      r.size,
    )).flatten(),
  )
}

#pairs(d.software + (("Model SHA-256", meta.model_sha256),))

batman measures the proposals against the diagnoses given in the cohort file; it does not choose
the rules. The laboratory reviews these results, chooses the values, records the decision here
and approves the rules file.

#signoff(d.signoff)
