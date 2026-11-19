// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fonts of the rendering world: the laboratory's font files (decision D9), each hashed, plus
//! two embedded open-licence fallbacks so a draft always renders. No system font is ever used,
//! so the same inputs give the same PDF on every machine.

use std::fs;
use std::path::Path;

use typst::foundations::Bytes;
use typst::text::{Font, FontBook};

use crate::error::{Error, Result};
use crate::ingest::fsutil::{read_stable, sha256_hex};
use crate::model::lab::Fonts;
use crate::report::{FALLBACK_MONO, FALLBACK_TEXT, FileRow, FontChoice};

/// Characters that carry meaning on the report (state icons, stability marks, separators).
/// At least one loaded font must have each of them.
pub const REQUIRED_GLYPHS: &str = "✔✘◐⚠○✎·—";

/// The fonts available to the renderer.
#[derive(Debug, Clone)]
pub struct FontStore {
    /// Fonts in book order.
    pub fonts: Vec<Font>,
    /// Records for the provenance appendix.
    pub records: Vec<FileRow>,
    /// Font families with fallbacks, restricted to available families.
    pub choice: FontChoice,
    /// Notes for the draft (missing families, fallbacks used).
    pub notes: Vec<String>,
}

impl FontStore {
    /// The font book of [`Self::fonts`].
    #[must_use]
    pub fn book(&self) -> FontBook {
        FontBook::from_fonts(&self.fonts)
    }
}

/// Loads the laboratory's fonts from `dir` (every `.ttf`, `.otf`, `.ttc` and `.otc` file, in
/// name order) and the embedded fallbacks, and resolves `wanted` against them.
///
/// # Errors
///
/// [`Error::Io`] if `dir` cannot be read, [`Error::Render`] if a file is not a font or a
/// required glyph is in no loaded font.
///
/// Implements: SRS-RND-001, SRS-RPT-001
pub fn load(dir: Option<&Path>, wanted: &Fonts) -> Result<FontStore> {
    let mut fonts = Vec::new();
    let mut records = Vec::new();
    if let Some(dir) = dir {
        let mut paths: Vec<_> = fs::read_dir(dir)
            .map_err(Error::io(dir))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(
                        e.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "ttc" | "otc"
                    )
                })
            })
            .collect();
        paths.sort();
        for path in paths {
            let (bytes, file) = read_stable(&path)?;
            let loaded: Vec<Font> = Font::iter(Bytes::new(bytes)).collect();
            if loaded.is_empty() {
                return Err(Error::Render {
                    message: format!("{} is not a font file", path.display()),
                });
            }
            let families: Vec<String> = loaded.iter().map(describe).collect();
            records.push(FileRow::new(families.join(", "), &file));
            fonts.extend(loaded);
        }
    }
    for data in typst_assets::fonts() {
        for font in Font::iter(Bytes::new(data)) {
            let family = font.info().family.clone();
            if family == FALLBACK_TEXT || family == FALLBACK_MONO {
                records.push(FileRow {
                    role: format!("{} (embedded fallback)", describe(&font)),
                    path: "typst-assets 0.15.1".into(),
                    size: crate::report::charts::thousands(data.len() as u64),
                    sha256: sha256_hex(data),
                });
                fonts.push(font);
            }
        }
    }
    let book = FontBook::from_fonts(&fonts);
    let mut notes = Vec::new();
    let mut resolve = |want: &str, fallback: &str, role: &str| -> Vec<String> {
        if book.contains_family(&want.to_lowercase()) {
            vec![want.to_owned(), fallback.to_owned()]
        } else {
            notes.push(format!(
                "Font \"{want}\" ({role}) is not among the laboratory's font files; the embedded fallback \"{fallback}\" is used. Issued reports will need the laboratory's fonts."
            ));
            vec![fallback.to_owned()]
        }
    };
    let choice = FontChoice {
        text: resolve(&wanted.text, FALLBACK_TEXT, "text"),
        heading: resolve(&wanted.heading, FALLBACK_TEXT, "headings"),
        mono: resolve(&wanted.mono, FALLBACK_MONO, "tables"),
    };
    notes.dedup();
    for c in REQUIRED_GLYPHS.chars() {
        if !fonts
            .iter()
            .any(|f| f.info().coverage.contains(u32::from(c)))
        {
            return Err(Error::Render {
                message: format!(
                    "no loaded font has the character {c:?} (U+{:04X})",
                    u32::from(c)
                ),
            });
        }
    }
    Ok(FontStore {
        fonts,
        records,
        choice,
        notes,
    })
}

fn describe(font: &Font) -> String {
    let v = font.info().variant;
    format!(
        "{} {:?} {}",
        font.info().family,
        v.style,
        v.weight.to_number()
    )
}

#[cfg(test)]
mod tests {
    use super::{REQUIRED_GLYPHS, load};
    use crate::model::lab::FontSet;
    use crate::model::lab::Orthography;

    /// Verifies: SRS-RND-001
    #[test]
    fn embedded_fallbacks_cover_every_meaningful_glyph() {
        let store = load(None, &FontSet::Source.families(Orthography::Sc)).unwrap();
        assert!(!store.fonts.is_empty());
        for c in REQUIRED_GLYPHS.chars() {
            assert!(
                store
                    .fonts
                    .iter()
                    .any(|f| f.info().coverage.contains(u32::from(c))),
                "{c}"
            );
        }
        assert_eq!(store.choice.text, ["Libertinus Serif"]);
        assert_eq!(store.choice.mono, ["DejaVu Sans Mono"]);
        assert!(store.notes.iter().any(|n| n.contains("Source Sans 3")));
        assert!(store.records.iter().all(|r| r.sha256.len() == 64));
    }

    /// Verifies: SRS-RND-001, SRS-RPT-001
    #[test]
    fn laboratory_fonts_are_hashed_and_preferred() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fonts");
        let store = load(Some(&dir), &FontSet::Source.families(Orthography::Sc)).unwrap();
        assert_eq!(store.choice.mono, ["JetBrains Mono", "DejaVu Sans Mono"]);
        let jb = store
            .records
            .iter()
            .find(|r| r.role.starts_with("JetBrains Mono"))
            .unwrap();
        assert!(jb.path.ends_with("JetBrainsMono-Regular.ttf"));
        assert_eq!(jb.sha256.len(), 64);
        assert!(!store.notes.iter().any(|n| n.contains("JetBrains")));
    }
}
