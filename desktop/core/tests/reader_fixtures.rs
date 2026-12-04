//! Offline fixtures shipped with the checkout. Missing files fail compilation.

use std::fs;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use monterrey_core::model::Kind;
use monterrey_core::{Core, Request, Response, Store};
use serde_json::Value;

const EPUB2: &[u8] = include_bytes!("fixtures/epub2-ncx-only.epub");
const EPUB3: &[u8] = include_bytes!("fixtures/epub3.epub");
const FIXED: &[u8] = include_bytes!("fixtures/fixed-layout.epub");
const SCRIPTED: &[u8] = include_bytes!("fixtures/scripted.epub");
const GUIDE: &[u8] = include_bytes!("fixtures/field-guide.pdf");
const SCAN: &[u8] = include_bytes!("fixtures/rotated-scan.pdf");
const LOCKED: &[u8] = include_bytes!("../../spike/pdf/testdata/locked.pdf");
const CBZ: &[u8] = include_bytes!("fixtures/nested.cbz");
const CBR: &[u8] = include_bytes!("fixtures/ordinary.cbr");
const SOLID_CBR: &[u8] = include_bytes!("fixtures/solid.cbr");
const LOW_LIMIT: &[u8] = include_bytes!("fixtures/low-limit.cbz");

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("monterrey-reader-fixtures-{}-{index}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn open(&self) -> Core {
        Core::new(Store::open(self.0.join("data"), self.0.join("cache")))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(path: &str) -> Request<'_> {
    Request { method: "GET", path, query: "", body: b"" }
}

fn get(core: &Core, path: &str) -> Response {
    core.handle(&request(path))
}

fn get_json(core: &Core, path: &str) -> Value {
    let response = get(core, path);
    assert_eq!(response.status, 200, "{path}");
    serde_json::from_slice(&response.body).expect(path)
}

#[test]
fn opens_reflowable_fixed_layout_and_scripted_epubs() {
    let profile = Profile::new();
    let core = profile.open();
    let fixtures = [
        ("epub2.epub", EPUB2, "An EPUB 2 Fixture", "Chapter 1", "OEBPS/ch1.xhtml"),
        ("epub3.epub", EPUB3, "An EPUB 3 Fixture", "Chapter 1", "OEBPS/ch1.xhtml"),
        ("fixed-layout.epub", FIXED, "A Fixed Layout Fixture", "Cover", "OEBPS/p1.xhtml"),
        ("scripted.epub", SCRIPTED, "Scripted Fixture", "Fixture chapter", "OEBPS/chapter.xhtml"),
    ];
    for (name, bytes, title, first_toc, first_resource) in fixtures {
        let id = core.store.add_file(&profile.write(name, bytes), None).expect(name);
        let book = get_json(&core, &format!("/api/books/{id}"));
        assert_eq!(book["format"], "epub", "{name}");
        assert_eq!(book["title"], title, "{name}");
        assert_eq!(book["contents"][0]["title"], first_toc, "{name}");
        let publication = format!("/api/books/{id}/pub");
        let manifest = get_json(&core, &format!("{publication}/manifest.json"));
        assert_eq!(manifest["readingOrder"][0]["href"], first_resource, "{name}");
        let positions = get_json(&core, &format!("{publication}/~readium/positions.json"));
        assert_eq!(positions["total"], book["pageCount"], "{name}");
        let first = get(&core, &format!("{publication}/{first_resource}"));
        assert_eq!(first.status, 200, "{name}");
        let xhtml = String::from_utf8(first.body).unwrap();
        if name == "fixed-layout.epub" {
            let mut epub = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut package = String::new();
            epub.by_name("OEBPS/content.opf").unwrap().read_to_string(&mut package).unwrap();
            assert!(package.contains("<meta property=\"rendition:layout\">pre-paginated</meta>"));
            assert!(xhtml.contains("width=600, height=800"));
            assert_eq!(get(&core, &format!("{publication}/OEBPS/images/p1.jpg")).status, 200);
        } else if name == "scripted.epub" {
            assert!(xhtml.contains("https://reader-fixture.invalid/pixel.png"));
            assert!(xhtml.contains("src=\"label.js\""));
            assert_eq!(get(&core, &format!("{publication}/OEBPS/label.js")).status, 200);
        }
    }
}

#[test]
fn reads_nested_cbz_and_both_rar_layouts_in_natural_order() {
    let profile = Profile::new();
    let core = profile.open();
    for (name, bytes, kind) in
        [("nested.cbz", CBZ, Kind::Cbz), ("ordinary.cbr", CBR, Kind::Cbr), ("solid.cbr", SOLID_CBR, Kind::Cbr)]
    {
        let file = profile.write(name, bytes);
        let id = core.store.add_file(&file, None).expect(name);
        let book = core.store.book(&id).unwrap();
        assert_eq!(book.kind, kind, "{name}");
        if kind == Kind::Cbr {
            let archive = unrar::Archive::new(&file).open_for_listing().expect(name);
            assert_eq!(archive.is_solid(), name == "solid.cbr", "{name}");
        }
        assert_eq!(book.title, "Fixture Series #2: A Generated Issue", "{name}");
        assert_eq!(book.series, "Fixture Series", "{name}");
        assert!(book.has_cover, "{name}");
        let pages = get_json(&core, &format!("/api/books/{id}/pages"));
        assert_eq!(pages["readingDirection"], "rtl", "{name}");
        let pages = pages["pages"].as_array().unwrap();
        assert_eq!(pages.len(), 2, "{name}");
        // Read page 2 first to exercise a cold solid RAR with a non-sequential request.
        for (index, leaf, width) in [(1, "10.png", 96), (0, "2.png", 48)] {
            assert!(pages[index]["href"].as_str().unwrap().ends_with(leaf), "{name}");
            let response = get(&core, pages[index]["url"].as_str().unwrap());
            assert_eq!((response.status, response.mime.as_str()), (200, "image/png"), "{name}");
            let image = image::load_from_memory(&response.body).expect(name);
            assert_eq!((image.width(), image.height()), (width, 64), "{name}");
        }
    }
}

#[test]
fn serves_pdf_fixtures_to_the_inspector_byte_for_byte() {
    let profile = Profile::new();
    let core = profile.open();
    for (name, bytes) in [("guide.pdf", GUIDE), ("rotated-scan.pdf", SCAN), ("locked.pdf", LOCKED)] {
        let id = core.store.add_file(&profile.write(name, bytes), None).expect(name);
        assert_eq!(core.store.book(&id).unwrap().kind, Kind::Pdf, "{name}");
        let path = format!("/api/books/{id}");
        assert_eq!(get_json(&core, &path)["pdfImport"]["state"], "pending", "{name}");
        let response =
            core.handle_with_range(&request(&format!("{path}/file")), Some(&format!("bytes=0-{}", bytes.len() - 1)));
        assert_eq!((response.status, response.mime.as_str()), (206, "application/pdf"), "{name}");
        assert_eq!(response.body, bytes, "{name}");
        assert_eq!(get(&core, &format!("{path}/pages/0")).status, 404, "{name}");
    }
}

#[test]
fn rejects_wrong_signatures_and_truncated_archives() {
    let profile = Profile::new();
    let core = profile.open();
    for (extension, good) in [("epub", EPUB3), ("cbz", CBZ), ("cbr", SOLID_CBR)] {
        let truncated = profile.write(&format!("truncated.{extension}"), &good[..16]);
        assert!(core.store.add_file(&truncated, None).is_err(), "{extension}");
    }
    for extension in ["epub", "cbz", "cbr", "pdf"] {
        let corrupt = profile.write(&format!("corrupt.{extension}"), b"This is plain fixture text.\n");
        assert!(core.store.add_file(&corrupt, None).is_err(), "{extension}");
    }
    assert!(core.store.books().is_empty());
}

#[test]
fn ships_small_inputs_for_configurable_limit_tests() {
    let mut archive = zip::ZipArchive::new(Cursor::new(LOW_LIMIT)).unwrap();
    assert_eq!(archive.len(), 9);
    let mut first_page = Vec::new();
    archive.by_name("1.png").unwrap().read_to_end(&mut first_page).unwrap();
    let size = imagesize::blob_size(&first_page).unwrap();
    assert_eq!((size.width, size.height), (65, 65));
}
