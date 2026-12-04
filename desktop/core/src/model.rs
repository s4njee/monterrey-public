//! What the library remembers about a book, saved in library.json.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The file types the reader opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Epub,
    Pdf,
    Cbz,
    Cbr,
}

impl Kind {
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        match path.extension()?.to_string_lossy().to_lowercase().as_str() {
            "epub" => Some(Kind::Epub),
            "pdf" => Some(Kind::Pdf),
            "cbz" => Some(Kind::Cbz),
            "cbr" => Some(Kind::Cbr),
            _ => None,
        }
    }

    /// The API presents both comic archive formats as "cbz".
    pub fn format(self) -> &'static str {
        match self {
            Kind::Epub => "epub",
            Kind::Pdf => "pdf",
            Kind::Cbz | Kind::Cbr => "cbz",
        }
    }

    pub fn is_comic(self) -> bool {
        matches!(self, Self::Cbz | Self::Cbr)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpineItem {
    pub href: String,
    pub positions: usize,
    pub words: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TocEntry {
    pub title: String,
    pub href: String,
    /// How far into its file the entry's #fragment is (0–1), as on the server.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub progression: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TocEntry>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

impl PageInfo {
    pub fn spread(&self) -> bool {
        self.width > 0 && self.width > self.height
    }
}

/// Bump when extraction learns something new: books from an older version are
/// re-read on the next scan even if the file hasn't changed.
pub const EXTRACT_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub fingerprint: String,
    pub size: u64,
    pub mtime: i64,
    pub added_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub extract_version: u32,
    /// The folder (library) it was found in; None for a file opened on its own.
    #[serde(default)]
    pub folder: Option<PathBuf>,

    pub title: String,
    #[serde(default)]
    pub sort_title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub series: String,
    #[serde(default)]
    pub series_index: Option<f64>,
    #[serde(default)]
    pub year: Option<i64>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub identifiers: Vec<String>,
    /// "ltr" or "rtl".
    pub reading_direction: String,
    pub page_count: usize,
    #[serde(default)]
    pub word_count: usize,
    #[serde(default)]
    pub has_cover: bool,
    #[serde(default)]
    pub spine: Vec<SpineItem>,
    #[serde(default)]
    pub toc: Vec<TocEntry>,
    #[serde(default)]
    pub pages: Vec<PageInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_title: Option<String>,
    /// On the signed-in server only: no file on this computer (D2).
    #[serde(skip)]
    pub remote: bool,
    /// The server's id for this file (a download, or a local copy of a server
    /// book). The server's ids are its own, not the fingerprint, so a linked
    /// book is shown and synced under this id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    /// The id this computer files it under (covers, library.json). Set when the
    /// book is shown under its server id; otherwise the same as `id`.
    #[serde(skip)]
    pub local_id: String,
}

impl Book {
    pub(crate) fn pdf_pending(&self) -> bool {
        self.kind == Kind::Pdf && !self.remote && self.page_count == 0 && self.pdf_error.is_none()
    }

    /// The book as the API shows it: under its server id when it has one.
    pub fn presented(mut self) -> Self {
        self.local_id = self.id.clone();
        if let Some(server) = self.server_id.clone() {
            self.id = server;
        }
        self
    }
}
