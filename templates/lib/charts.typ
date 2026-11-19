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
    text(size: 7.5pt, weight: "bold", hyphenate: true, m.call)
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
    for s in c.series {
      let pts = s.points.map(p => (xpos(p.at(0)), top + ypos(p.at(1))))
      if pts.len() >= 2 {
        place(curve(stroke: stroke-of(s), curve.move(pts.first()), ..pts.slice(1).map(p => curve.line(p))))
      } else if pts.len() == 1 {
        let p = pts.first()
        place(dx: p.at(0) - 1.5pt, dy: p.at(1) - 1.5pt, circle(radius: 1.5pt, fill: rgb(s.color)))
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
