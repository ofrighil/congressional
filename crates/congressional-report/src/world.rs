use jiff::Timestamp;
use jiff::tz::TimeZone;
use log::warn;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World, WorldExt};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

use crate::error::{Error, Result};

const MAIN: &str = "report.typ";
const DATA: &str = "data.json";

// Everything a template can see: itself, the report data, and Typst's bundled
// fonts. No filesystem, no system fonts, no packages, no clock.
struct ReportWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: Source,
    data_id: FileId,
    data: Bytes,
}

impl ReportWorld {
    fn new(template: &str, data: Vec<u8>) -> Self {
        let fonts: Vec<Font> = typst_assets::fonts()
            .flat_map(|font| Font::iter(Bytes::new(font)))
            .collect();
        Self {
            library: LazyHash::new(Library::builder().build()),
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
            main: Source::new(file_id(MAIN), template.to_owned()),
            data_id: file_id(DATA),
            data: Bytes::new(data),
        }
    }

    fn describe(&self, diagnostic: &SourceDiagnostic) -> String {
        let mut out = String::new();
        if let Some(id) = diagnostic.span.id() {
            out.push_str(id.vpath().get_without_slash());
            if id == self.main.id()
                && let Some(range) = self.range(diagnostic.span)
                && let Some((line, column)) = self.main.lines().byte_to_line_column(range.start)
            {
                out.push_str(&format!(":{}:{}", line + 1, column + 1));
            }
            out.push_str(": ");
        }
        out.push_str(&diagnostic.message);
        for hint in &diagnostic.hints {
            out.push_str(&format!("\n  hint: {}", hint.v));
        }
        out
    }

    fn fail(&self, diagnostics: &[SourceDiagnostic]) -> Error {
        Error::Typst {
            diagnostics: diagnostics.iter().map(|d| self.describe(d)).collect(),
        }
    }
}

impl World for ReportWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(not_found(id))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.data_id {
            Ok(self.data.clone())
        } else {
            Err(not_found(id))
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

pub(crate) fn render(template: &str, data: Vec<u8>, generated_at: Timestamp) -> Result<Vec<u8>> {
    let world = ReportWorld::new(template, data);
    let compiled = typst::compile::<PagedDocument>(&world);
    for warning in &compiled.warnings {
        warn!("report template: {}", world.describe(warning));
    }
    let document = compiled.output.map_err(|errors| world.fail(&errors))?;
    let options = PdfOptions {
        creator: Smart::Custom(Some(format!("congressional {}", env!("CARGO_PKG_VERSION")))),
        timestamp: pdf_timestamp(generated_at),
        ..PdfOptions::default()
    };
    typst_pdf::pdf(&document, &options).map_err(|errors| world.fail(&errors))
}

fn pdf_timestamp(at: Timestamp) -> Option<typst_pdf::Timestamp> {
    let utc = at.to_zoned(TimeZone::UTC).datetime();
    let datetime = Datetime::from_ymd_hms(
        utc.year().into(),
        utc.month().try_into().ok()?,
        utc.day().try_into().ok()?,
        utc.hour().try_into().ok()?,
        utc.minute().try_into().ok()?,
        utc.second().try_into().ok()?,
    )?;
    Some(typst_pdf::Timestamp::new_utc(datetime))
}

fn file_id(path: &str) -> FileId {
    let vpath = VirtualPath::new(path).expect("static path is valid");
    RootedPath::new(VirtualRoot::Project, vpath).intern()
}

fn not_found(id: FileId) -> FileError {
    FileError::NotFound(id.vpath().get_with_slash().into())
}
