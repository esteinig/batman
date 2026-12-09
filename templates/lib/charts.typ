// SPDX-License-Identifier: AGPL-3.0-or-later
// Clinical timelines drawn with Typst primitives only (no packages). batman computes every
// position (x from 0 to 1, each time point at the centre of an equal-width column), the call at
// each time point, the marker labels and the ticks; this file only draws them. Lines differ by
// dash pattern and legend text as well as colour, and every call is written out in words.

#let stroke-of(s) = (paint: rgb(s.color), thickness: 1.1pt, dash: s.dash)

#let card-border(m) = {
  let t = if m.current { 1.4pt } else { 0.7pt }
  if m.style == "solid" {
    t + black
  } else if m.style == "dashed" {
    (paint: black, thickness: t, dash: "dashed")
  } else {
    (paint: luma(120), thickness: t, dash: "dashed")
  }
}

// The heading of one time point: when, the top-ranking call, and its support.
#let card(m, width) = block(
  width: width,
  inset: (x: 3pt, y: 2.5pt),
  radius: 2pt,
  fill: if m.current { luma(242) } else { white },
  stroke: card-border(m),
  {
    set par(leading: 0.3em, justify: false)
    set align(center)
    text(size: 6.5pt, fill: luma(60))[#m.icon T0+#m.time#if m.current [ · this report]]
    linebreak()
    // Class names wrap at spaces only: a diagnosis is never split with a hyphen of its own.
    text(size: 7.5pt, weight: "bold", hyphenate: false, m.call)
    linebreak()
    text(size: 6.3pt, fill: luma(40), m.detail)
  },
)

// Label tops for markers of one time point: as close to their markers as they can be without
// overlapping, kept inside the plot.
#let spread(items, h) = {
  let tops = ()
  let prev = none
  for it in items {
    let want = it.y - it.height / 2
    let top = if prev == none { calc.max(want, 0pt) } else { calc.max(want, prev) }
    tops.push(top)
    prev = top + it.height + 1pt
  }
  let over = if tops.len() > 0 { tops.last() + items.last().height - h } else { 0pt }
  if over > 0pt { tops = tops.map(t => calc.max(t - over, 0pt)) }
  tops
}

#let legend(series) = {
  set text(size: 7pt)
  for s in series {
    box(width: 16pt, height: 7pt, place(dy: 3.5pt, line(length: 16pt, stroke: stroke-of(s))))
    h(3pt)
    s.name
    h(10pt)
  }
}

#let timeline(c, height) = layout(size => {
  let lm = 30pt
  let rm = 40pt
  let bm = 13pt
  let w = size.width - lm - rm
  let k = calc.max(c.milestones.len(), 1)
  let colw = w / k
  let h = height
  let xpos(x) = lm + w * x
  let ypos(y) = h - h * (calc.min(y, c.y_max) / c.y_max)

  // Headings: one card per time point, centred on its column.
  let cardw = colw - 4pt
  let cardh = c.milestones.fold(0pt, (acc, m) => calc.max(acc, measure(card(m, cardw)).height))
  let top = cardh + 6pt

  box(width: size.width, height: top + h + bm, {
    // The report's own time point: a shaded column.
    for (i, m) in c.milestones.enumerate() {
      if m.current {
        place(dx: lm + colw * i, dy: top, rect(width: colw, height: h, fill: luma(246), stroke: none))
      }
    }
    for (i, m) in c.milestones.enumerate() {
      let cx = lm + colw * (i + 0.5)
      place(dx: lm + colw * i + 2pt, dy: 0pt, block(height: cardh, card(m, cardw)))
      place(line(start: (cx, cardh), end: (cx, top), stroke: if m.current { 1pt + black } else { 0.6pt + luma(120) }))
    }

    // Axes, grid and reference lines.
    for t in c.y_ticks {
      let y = top + ypos(t.value)
      place(line(start: (lm, y), end: (lm + w, y), stroke: 0.3pt + luma(220)))
      place(dx: 0pt, dy: y - 3.5pt, box(width: lm - 4pt, align(right, text(size: 6pt, t.label))))
    }
    for (i, t) in c.x_ticks.enumerate() {
      let x = xpos(t.value)
      let current = i > 0 and c.milestones.at(i - 1).current
      if i > 0 {
        place(line(
          start: (x, top),
          end: (x, top + h),
          stroke: if current { 0.9pt + luma(40) } else { (paint: luma(150), thickness: 0.5pt, dash: "dotted") },
        ))
      }
      place(line(start: (x, top + h), end: (x, top + h + 2pt), stroke: 0.5pt))
      place(dx: x - 18pt, dy: top + h + 3pt, box(width: 36pt, align(center, text(
        size: 6.3pt,
        weight: if current { "bold" } else { "regular" },
        t.label,
      ))))
    }
    place(line(start: (lm, top), end: (lm, top + h), stroke: 0.6pt))
    place(line(start: (lm, top + h), end: (lm + w, top + h), stroke: 0.6pt))
    for th in c.thresholds {
      let y = top + ypos(th.value)
      place(line(start: (lm, y), end: (lm + w, y), stroke: (paint: luma(70), thickness: 0.6pt, dash: "dashed")))
      place(dx: lm + w + 3pt, dy: y - 3.5pt, text(size: 6pt, th.label))
    }

    // Lines.
    // Each unbroken run of a line is drawn on its own: a line never bridges a gap in the data.
    for s in c.series {
      for seg in s.segments {
        let pts = seg.map(p => (xpos(p.at(0)), top + ypos(p.at(1))))
        if pts.len() >= 2 {
          place(curve(stroke: stroke-of(s), curve.move(pts.first()), ..pts.slice(1).map(p => curve.line(p))))
        } else if pts.len() == 1 {
          let p = pts.first()
          place(dx: p.at(0) - 1.5pt, dy: p.at(1) - 1.5pt, circle(radius: 1.5pt, fill: rgb(s.color)))
        }
      }
    }

    // Haloed markers.
    for m in c.markers {
      let x = xpos(m.x)
      let y = top + ypos(m.y)
      place(dx: x - 7pt, dy: y - 7pt, circle(radius: 7pt, fill: rgb(m.color).transparentize(72%), stroke: none))
      if m.strong {
        place(dx: x - 5pt, dy: y - 5pt, circle(radius: 5pt, fill: none, stroke: 1pt + black))
      }
      place(dx: x - 3.4pt, dy: y - 3.4pt, circle(radius: 3.4pt, fill: rgb(m.color), stroke: 0.8pt + white))
    }

    // Labels with their statistics, right of each time point, spread so they never overlap.
    for i in range(c.milestones.len()) {
      let items = c.markers
        .filter(m => m.stage == i)
        .map(m => {
          let body = box(
            fill: white.transparentize(12%),
            inset: (x: 1.5pt, y: 1pt),
            radius: 1pt,
            {
              set par(leading: 0.4em)
              set text(size: 6.3pt, weight: if m.strong { "bold" } else { "regular" })
              m.lines.join("\n")
            },
          )
          (m: m, y: ypos(m.y), body: body, height: measure(body).height)
        })
        .sorted(key: it => it.y)
      let tops = spread(items, h)
      for (it, t) in items.zip(tops) {
        let x = xpos(it.m.x)
        let mid = t + it.height / 2
        if calc.abs(mid - it.y) > 2.5pt {
          place(line(start: (x + 7pt, top + it.y), end: (x + 10pt, top + mid), stroke: 0.4pt + luma(110)))
        }
        place(dx: x + 10pt, dy: top + t, it.body)
      }
    }
  })
})

#let chart(c, height: 40mm) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: c.alt,
  block(width: 100%, breakable: false)[
    #set align(left)
    #text(size: 8pt, weight: "bold", c.title) #text(size: 7pt)[(#c.y_label at each time point since T0)]
    #v(1pt)
    #timeline(c, height)
    #if c.series.len() > 0 { legend(c.series) } else { text(size: 7pt)[No data at this time point.] }
    #linebreak()
    #text(size: 6.5pt, fill: luma(60))[#c.key Time points are equally spaced; time is linear between them.]
  ],
)

// Lineage bars (leukaemia): the latest scores of a classifier summed by lineage, one labelled
// bar per lineage on a 0–100 scale. batman computes every value (0–1) and the order.
#let lineage-bars(c) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: c.alt,
  block(width: 100%, breakable: false)[
    #set align(left)
    #text(size: 8pt, weight: "bold")[Scores by lineage] #text(size: 7pt)[(latest update, class scores summed, 0–100)]
    #v(2pt)
    #grid(
      columns: (auto, 1fr, auto),
      column-gutter: 6pt,
      row-gutter: 3pt,
      align: (left + horizon, left + horizon, right + horizon),
      ..c.bars.map(b => (
        text(size: 7.5pt)[#b.lineage #text(size: 6.5pt, fill: luma(60))[(#b.classes)]],
        layout(size => box(width: size.width, height: 7pt, {
          place(rect(width: size.width, height: 7pt, fill: luma(248), stroke: 0.4pt + luma(170)))
          place(rect(width: size.width * b.value, height: 7pt, fill: luma(120), stroke: 0.5pt + black))
        })),
        text(size: 7.5pt, weight: "bold", b.score),
      )).flatten(),
    )
    #text(size: 6.5pt, fill: luma(60))[Number of classes summed in brackets. A lineage score is the sum of its class scores; it is not a call.]
  ],
)

// MGMT gauge: a 0–100 % bar with the value filled, the borderline zone outlined and hatched
// over it, and the cut-off as a dashed line. Every position is computed by batman (0–1); the
// value and status are written above the marker and the key below.
#let mgmt-gauge(g, height: 20mm) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: g.alt,
  block(width: 100%, breakable: false, layout(size => {
    let lm = 4pt
    let w = size.width - 2 * lm
    let top = 12pt
    let bar = 9pt
    let x(v) = lm + w * v
    box(width: size.width, height: height, {
      place(dx: lm, dy: top, rect(width: w, height: bar, fill: luma(250), stroke: 0.6pt + luma(60)))
      place(dx: x(0), dy: top, rect(width: w * g.value, height: bar, fill: luma(150), stroke: none))
      place(dx: x(g.zone_from), dy: top, rect(
        width: w * (g.zone_to - g.zone_from),
        height: bar,
        fill: tiling(size: (4pt, 4pt), line(start: (0pt, 4pt), end: (4pt, 0pt), stroke: 0.5pt + black)),
        stroke: 0.8pt + black,
      ))
      place(line(start: (x(g.cutoff), top - 3pt), end: (x(g.cutoff), top + bar + 3pt), stroke: (
        paint: black,
        thickness: 1.2pt,
        dash: "dashed",
      )))
      place(dx: x(g.value) - 4pt, dy: top - 7pt, polygon(
        fill: black,
        (0pt, 0pt),
        (8pt, 0pt),
        (4pt, 6pt),
      ))
      let label = text(size: 7pt, weight: "bold")[#g.label · #g.status]
      let lw = measure(label).width
      let lx = calc.min(calc.max(x(g.value) - lw / 2, 0pt), size.width - lw)
      place(dx: lx, dy: -2pt, box(fill: white, inset: (x: 1pt), label))
      for t in g.ticks {
        place(line(start: (x(t.value), top + bar), end: (x(t.value), top + bar + 2pt), stroke: 0.5pt))
        place(dx: x(t.value) - 8pt, dy: top + bar + 3pt, box(width: 16pt, align(center, text(size: 6pt, t.label))))
      }
      place(dx: lm, dy: top + bar + 12pt, text(size: 6.3pt, fill: luma(40), g.key))
    })
  })),
)

// MGMT promoter CpG island, CpG by CpG: + strand lollipops above the axis, − strand below,
// stem length and head shade from % methylated (0–100 %), hollow heads where reads are too
// few. batman computes every x (0–1) and value; numbered CpGs are marked on the axis.
#let shade(v) = color.mix((rgb("#08306B"), v * 100%), (white, (1 - v) * 100%))

#let mgmt-lollipop(l, height: 54mm) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: l.alt,
  block(width: 100%, breakable: false, layout(size => {
    let lm = 34pt
    let rm = 6pt
    let w = size.width - lm - rm
    let reach = 17mm
    let mid = 4pt + reach
    let x(v) = lm + w * v
    box(width: size.width, height: height, {
      // Scales: 0, 50 and 100 % on each strand.
      for (sign, name) in ((-1, "+ strand"), (1, "− strand")) {
        for v in (0.5, 1.0) {
          let y = mid + sign * reach * v
          place(line(start: (lm, y), end: (lm + w, y), stroke: (paint: luma(215), thickness: 0.3pt, dash: "dotted")))
          place(dx: 0pt, dy: y - 3.5pt, box(width: lm - 3pt, align(right, text(size: 5.5pt)[#calc.round(v * 100) %])))
        }
        place(dx: 0pt, dy: mid + sign * reach * 0.25 - 3.5pt, box(width: lm - 3pt, align(right, text(size: 6pt, weight: "bold", name))))
      }
      for p in l.pops {
        let sign = if p.strand == "+" { -1 } else { 1 }
        let y = mid + sign * reach * p.value
        place(line(start: (x(p.x), mid), end: (x(p.x), y), stroke: 0.4pt + luma(90)))
        let r = 1.7pt
        if p.low {
          place(dx: x(p.x) - r, dy: y - r, circle(radius: r, fill: white, stroke: (paint: luma(110), thickness: 0.5pt, dash: "densely-dotted")))
        } else {
          place(dx: x(p.x) - r, dy: y - r, circle(radius: r, fill: shade(p.value), stroke: 0.4pt + black))
        }
      }
      place(line(start: (lm, mid), end: (lm + w, mid), stroke: 0.8pt + black))
      for m in l.marks {
        let mark = (paint: rgb("#D55E00"), thickness: 0.5pt, dash: "dashed")
        place(line(start: (x(m.x), mid - reach - 1pt), end: (x(m.x), mid + reach + 2pt), stroke: mark))
        // Numbers spread apart by batman, each with a leader to its CpG.
        place(line(start: (x(m.label_x), mid - reach - 5pt), end: (x(m.x), mid - reach - 1pt), stroke: 0.4pt + rgb("#D55E00")))
        place(dx: x(m.label_x) - 4pt, dy: mid - reach - 12pt, box(width: 8pt, align(center, text(size: 6pt, weight: "bold", fill: rgb("#A0410D"), m.label))))
      }
      let base = mid + reach + 4pt
      for t in l.ticks {
        place(line(start: (x(t.value), base), end: (x(t.value), base + 2pt), stroke: 0.5pt))
        place(dx: x(t.value) - 24pt, dy: base + 3pt, box(width: 48pt, align(center, text(size: 5.5pt, t.label))))
      }
      place(dx: lm, dy: base + 11pt, text(size: 6.3pt, fill: luma(40))[#l.region. #l.key])
    })
  })),
)

// Copy number by chromosome arm: one bar per autosome arm from 0 to its median, dashed lines at
// the gain and loss thresholds. Called arms are drawn dark and marked + or −, so the call does
// not depend on shade alone; arms without data are left empty.
#let cnv-chart(c, height: 42mm) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: c.alt,
  block(width: 100%, breakable: false, layout(size => {
    let lm = 26pt
    let rm = 34pt
    let w = size.width - lm - rm
    let h = height
    let n = calc.max(c.bars.len(), 1)
    let bw = w / n
    let ypos(v) = h / 2 - (h / 2) * (v / c.y_max)
    box(width: size.width, height: h + 22pt, {
      for t in c.y_ticks {
        let y = ypos(t.value)
        place(line(start: (lm, y), end: (lm + w, y), stroke: 0.3pt + luma(225)))
        place(dx: 0pt, dy: y - 3.5pt, box(width: lm - 4pt, align(right, text(size: 6pt, t.label))))
      }
      for (i, ch) in c.chromosomes.enumerate() {
        if calc.rem(i, 2) == 1 {
          place(dx: lm + bw * ch.first, dy: 0pt, rect(width: bw * ch.count, height: h, fill: luma(246), stroke: none))
        }
      }
      place(line(start: (lm, ypos(0)), end: (lm + w, ypos(0)), stroke: 0.6pt + black))
      for th in c.thresholds {
        let y = ypos(th.value)
        place(line(start: (lm, y), end: (lm + w, y), stroke: (paint: luma(60), thickness: 0.6pt, dash: "dashed")))
        place(dx: lm + w + 3pt, dy: y - 3.5pt, text(size: 6pt, th.label))
      }
      for (i, b) in c.bars.enumerate() {
        if b.value != none {
          let y0 = ypos(0)
          let y1 = ypos(b.value)
          let fill = if b.call == "gain" or b.call == "loss" { luma(40) } else { luma(175) }
          place(dx: lm + bw * i + bw * 0.15, dy: calc.min(y0, y1), rect(
            width: bw * 0.7,
            height: calc.abs(y1 - y0),
            fill: fill,
            stroke: none,
          ))
          if b.mark != "" {
            let my = if b.value >= 0 { y1 - 8pt } else { y1 + 1pt }
            place(dx: lm + bw * i, dy: my, box(width: bw, align(center, text(size: 6.5pt, weight: "bold", b.mark))))
          }
        }
      }
      for ch in c.chromosomes {
        place(dx: lm + bw * ch.first, dy: h + 3pt, box(width: bw * ch.count, align(center, text(size: 5.8pt, ch.label))))
      }
      place(dx: lm, dy: h + 12pt, text(size: 6.3pt, fill: luma(60))[Autosomes 1–22, p then q arm; bar = median of the arm's calling bins (track as in the table below, 0 = expected).])
    })
  })),
)
