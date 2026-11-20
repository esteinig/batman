// SPDX-License-Identifier: AGPL-3.0-or-later
// Page frame: running header with the patient banner, footer with page x of y, watermark.

#let rule = line(length: 100%, stroke: 0.5pt + luma(60))

#let badge(d) = box(
  stroke: 1pt + black,
  inset: (x: 5pt, y: 3pt),
  radius: 2pt,
  text(weight: "bold", size: 8.5pt, d.report.badge),
)

#let header(d) = {
  set text(size: 8pt)
  let lab = [
    #text(size: 10pt, weight: "bold", d.lab.name) \
    #d.lab.address#if d.lab.phone != "" [ · #d.lab.phone] \
    #d.lab.accreditation
  ]
  let left = if d.lab.logo != none {
    grid(
      columns: (auto, 1fr),
      gutter: 6pt,
      image(d.lab.logo, height: 12mm, alt: d.lab.logo_alt),
      lab,
    )
  } else { lab }
  grid(
    columns: (1fr, auto),
    gutter: 8pt,
    left,
    align(right)[
      #badge(d) \
      #v(1pt)
      Report #text(weight: "bold", d.report.id) · #d.report.version \
      #d.report.title
    ],
  )
  v(-2pt)
  rule
  v(-4pt)
  let p = d.patient
  let s = d.specimen
  let r = d.requester
  grid(
    columns: (auto, 1fr),
    column-gutter: 6pt,
    row-gutter: 3pt,
    text(weight: "bold")[Patient],
    [#text(weight: "bold", p.name) · #p.id_label #text(weight: "bold", p.id) · DOB #p.dob · Sex #p.sex],
    text(weight: "bold")[Specimen],
    [#s.id · #s.kind, #s.site · ROBIN sample #s.robin_sample_id],
    text(weight: "bold")[Times],
    [Collected #s.collected · Received #s.received],
    text(weight: "bold")[Requester],
    [#r.name#if r.location != "" [, #r.location]#if r.contact != "" [ · #r.contact]],
  )
  v(-4pt)
  rule
}

#let footer(d) = context {
  set text(size: 7pt)
  rule
  v(-4pt)
  grid(
    columns: (1fr, auto),
    [#d.report.id · #d.report.version · #d.patient.id_label #d.patient.id · #d.report.issued],
    [Page #counter(page).display() of #counter(page).final().first()],
  )
  v(-4pt)
  [#d.lab.statement Confidential: contains patient information.]
}

#let watermark(d) = if d.report.watermark != none {
  place(center + horizon, rotate(-35deg, text(
    size: 96pt,
    weight: "bold",
    fill: luma(228),
    d.report.watermark,
  )))
}

#let frame(d, body) = {
  set document(
    title: d.report.title + " · " + d.report.id,
    author: d.lab.name,
    keywords: (d.report.id, d.report.status_label, d.report.kind_label),
  )
  set text(font: d.style.fonts.text, size: 9pt, lang: d.style.lang, region: d.style.region)
  set par(justify: false, leading: 0.55em)
  set page(
    paper: d.style.paper,
    margin: (x: 18mm, top: 54mm, bottom: 26mm),
    header-ascent: 5mm,
    footer-descent: 4mm,
    header: header(d),
    footer: footer(d),
    background: watermark(d),
  )
  show heading: set text(font: d.style.fonts.heading)
  // Section headings are full-width bars, and the parts that start their own page (each
  // classifier, MGMT, copy number) are ruled, so that every page says what it holds.
  show heading.where(level: 1): it => {
    set text(size: 12pt, weight: "bold")
    block(width: 100%, above: 10pt, below: 8pt, inset: (x: 6pt, y: 5pt), fill: luma(232), stroke: (left: 3pt + black), it)
  }
  show heading.where(level: 2): it => {
    set text(size: 10.5pt, weight: "bold")
    block(width: 100%, above: 10pt, below: 6pt, inset: (bottom: 3pt), stroke: (bottom: 0.8pt + black), it)
  }
  body
}
