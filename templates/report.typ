// SPDX-License-Identifier: AGPL-3.0-or-later
// batman report: layout only. Every value comes from /data/report.json (batman.report/1),
// built and formatted by batman; the templates compute nothing.

#import "/lib/frame.typ": frame
#import "/lib/sections.typ": section

#let d = json("/data/report.json")
#let meta = json("/data/meta.json")

#show: frame.with(d)

#for s in d.sections {
  section(d, meta, s)
}
