// SPDX-License-Identifier: AGPL-3.0-or-later
// Headline call box (plan §4.3). The state is carried by icon, text and border style, never by
// colour alone; class names wrap and are never truncated.

#let border(style) = if style == "solid" {
  1.6pt + black
} else if style == "dashed" {
  (paint: black, thickness: 1.6pt, dash: "dashed")
} else {
  (paint: luma(110), thickness: 1.6pt, dash: "dashed")
}

#let callbox(h, timing, caution) = {
  block(
    width: 100%,
    inset: 10pt,
    radius: 3pt,
    breakable: false,
    stroke: border(h.style),
  )[
    #text(size: 8pt, tracking: 0.6pt, h.kicker)
    #v(1pt)
    #text(size: 16pt, weight: "bold", h.headline)
    #if h.family != none [
      \ #text(size: 10pt)[Family: #h.family]
    ]
    #if h.icc != none [
      \ #text(size: 9.5pt)[ICC: #h.icc]
    ]
    #if h.lineage != none [
      \ #text(size: 9.5pt)[Lineage: #h.lineage]
    ]
    #if h.candidates.len() > 0 [
      \ #text(size: 9pt)[Candidates: #h.candidates.join("; ")]
    ]
    #v(3pt)
    #text(size: 10pt, weight: "bold")[#h.icon #h.state_text] \
    #text(size: 8.5pt, h.agreement) \
    #text(size: 8.5pt)[Time point #text(weight: "bold", timing.timepoint) · data to #timing.cutoff] \
    #text(size: 8.5pt)[✎ #h.review_line]
    #if h.manual_tier != none {
      block(
        width: 100%,
        inset: 5pt,
        stroke: (paint: black, thickness: 0.8pt, dash: "dotted"),
        text(size: 9pt, weight: "bold", h.manual_tier),
      )
    }
  ]
  text(size: 8.5pt, style: "italic", caution)
}
