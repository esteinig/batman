// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Typst world batman compiles reports in. It serves only the embedded templates, the
//! report data, the laboratory's logo and the loaded fonts. Every other file, every package
//! import and the system clock are refused, so a template cannot read anything that is not in
//! the report model.

use std::collections::BTreeMap;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// Path of the main template inside the world.
pub const MAIN: &str = "/report.typ";

/// A closed set of files and fonts.
pub struct ReportWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    files: BTreeMap<String, Bytes>,
    main: FileId,
    today: Datetime,
}

impl ReportWorld {
    /// A world with `files` (absolute virtual paths such as `/data/report.json`) and `fonts`.
    /// `today` is what the template's `datetime.today()` returns: the report's own date, never
    /// the clock.
    ///
    /// Implements: SRS-RND-001
    #[must_use]
    pub fn new(files: BTreeMap<String, Bytes>, fonts: Vec<Font>, today: Datetime) -> Self {
        let book = FontBook::from_fonts(&fonts);
        Self {
            library: LazyHash::new(Library::builder().build()),
            book: LazyHash::new(book),
            fonts,
            files,
            main: id(MAIN),
            today,
        }
    }

    /// The same world compiling `path` instead of [`MAIN`].
    #[must_use]
    pub fn with_main(mut self, path: &str) -> Self {
        self.main = id(path);
        self
    }

    fn lookup(&self, id: FileId) -> FileResult<&Bytes> {
        let rooted = id.get();
        if !matches!(rooted.root(), VirtualRoot::Project) {
            return Err(FileError::AccessDenied);
        }
        let path = rooted.vpath().get_with_slash();
        self.files
            .get(path)
            .ok_or_else(|| FileError::NotFound(path.into()))
    }
}

/// The file ID of a virtual path in the project root.
///
/// # Panics
///
/// If `path` is not a valid virtual path (the paths used here are constants).
#[must_use]
pub fn id(path: &str) -> FileId {
    #[expect(clippy::expect_used, reason = "only called with constant, valid paths")]
    let vpath = VirtualPath::new(path).expect("valid virtual path");
    FileId::new(RootedPath::new(VirtualRoot::Project, vpath))
}

impl World for ReportWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        let bytes = self.lookup(id)?;
        if id.get().vpath().extension() != Some("typ") {
            return Err(FileError::NotSource);
        }
        let text = std::str::from_utf8(bytes.as_slice()).map_err(|_| FileError::InvalidUtf8)?;
        Ok(Source::new(id, text.to_owned()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.lookup(id).cloned()
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        Some(self.today)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use typst::foundations::{Bytes, Datetime};
    use typst_layout::PagedDocument;

    use super::{MAIN, ReportWorld};
    use crate::render::fonts;

    fn compile(main: &str) -> Result<PagedDocument, String> {
        let mut files = BTreeMap::new();
        files.insert(MAIN.to_owned(), Bytes::from_string(main.to_owned()));
        files.insert("/data/report.json".to_owned(), Bytes::from_string("{}"));
        let store = fonts::load(
            None,
            &crate::model::lab::FontSet::Source.families(crate::model::lab::Orthography::Sc),
        )
        .unwrap();
        let world = ReportWorld::new(
            files,
            store.fonts,
            Datetime::from_ymd_hms(2026, 11, 3, 14, 31, 2).unwrap(),
        );
        typst::compile::<PagedDocument>(&world).output.map_err(|e| {
            e.iter()
                .map(|d| d.message.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        })
    }

    /// Verifies: SRS-RND-001
    #[test]
    fn only_served_files_can_be_read() {
        assert!(compile("#json(\"/data/report.json\")").is_ok());
        let host = compile("#read(\"/etc/passwd\")").unwrap_err();
        assert!(host.contains("not found"), "{host}");
        let package = compile("#import \"@preview/cetz:0.3.0\": canvas").unwrap_err();
        assert!(!package.is_empty());
    }

    /// Verifies: SRS-RND-001
    #[test]
    fn today_is_the_report_date_not_the_clock() {
        let doc = compile("#datetime.today().display(\"[year]-[month]-[day]\")").unwrap();
        let mut text = String::new();
        crate::render::collect_text(&doc.pages()[0].frame, &mut text);
        assert_eq!(text.trim(), "2026-11-03");
    }
}
