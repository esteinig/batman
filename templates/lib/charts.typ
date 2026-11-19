// SPDX-License-Identifier: AGPL-3.0-or-later
// Line charts drawn with Typst primitives only (no packages). batman computes the points
// (at most 200 per line), ticks and thresholds; this file only draws them. Lines differ by dash
// pattern and legend text as well as colour.

#let stroke-of(s) = (paint: rgb(s.color), thickness: 1.1pt, dash: s.dash)

#let legend(series) = {
  set text(size: 7pt)
  for s in series {
    box(width: 16pt, height: 7pt, place(dy: 3.5pt, line(length: 16pt, stroke: stroke-of(s))))
    h(3pt)
    s.name
    h(10pt)
  }
}

#let plot(c, height) = layout(size => {
  let lm = 30pt
  let rm = 44pt
  let bm = 12pt
  let w = size.width - lm - rm
  let h = height
  let xpos(x) = lm + w * (x / c.x_max)
  let ypos(y) = h - h * (calc.min(y, c.y_max) / c.y_max)
  box(width: size.width, height: h + bm, {
    for t in c.y_ticks {
      place(line(start: (lm, ypos(t.value)), end: (lm + w, ypos(t.value)), stroke: 0.3pt + luma(215)))
      place(dx: 0pt, dy: ypos(t.value) - 3.5pt, box(width: lm - 4pt, align(right, text(size: 6pt, t.label))))
    }
    for t in c.x_ticks {
      place(line(start: (xpos(t.value), h), end: (xpos(t.value), h + 2pt), stroke: 0.5pt))
      place(dx: xpos(t.value) - 14pt, dy: h + 3pt, box(width: 28pt, align(center, text(size: 6pt, t.label))))
    }
    place(line(start: (lm, 0pt), end: (lm, h), stroke: 0.6pt))
    place(line(start: (lm, h), end: (lm + w, h), stroke: 0.6pt))
    for th in c.thresholds {
      place(line(
        start: (lm, ypos(th.value)),
        end: (lm + w, ypos(th.value)),
        stroke: (paint: luma(70), thickness: 0.6pt, dash: "dashed"),
      ))
      place(dx: lm + w + 3pt, dy: ypos(th.value) - 3.5pt, text(size: 6pt, th.label))
    }
    for s in c.series {
      let pts = s.points.map(p => (xpos(p.at(0)), ypos(p.at(1))))
      if pts.len() >= 2 {
        place(curve(
          stroke: stroke-of(s),
          curve.move(pts.first()),
          ..pts.slice(1).map(p => curve.line(p)),
        ))
      } else if pts.len() == 1 {
        let p = pts.first()
        place(dx: p.at(0) - 1.5pt, dy: p.at(1) - 1.5pt, circle(radius: 1.5pt, fill: rgb(s.color)))
      }
    }
  })
})

#let chart(c, height: 36mm) = figure(
  kind: "chart",
  supplement: [Chart],
  numbering: none,
  alt: c.alt,
  block(width: 100%, breakable: false)[
    #set align(left)
    #text(size: 8pt, weight: "bold", c.title) #text(size: 7pt)[(#c.y_label against time since T0)]
    #plot(c, height)
    #if c.series.len() > 0 { legend(c.series) } else { text(size: 7pt)[No data at this time point.] }
  ],
)
