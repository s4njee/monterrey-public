use std::fs;
use std::path::{Path, PathBuf};

use monterrey_core::{Core, Request, Response, Store};
use serde_json::{Value, json};

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("monterrey-local-pdf-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn open(&self) -> Core {
        Core::new(Store::open(self.0.join("data"), self.0.join("cache")))
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(core: &Core, method: &str, url: &str, body: Value) -> (u16, Value) {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let body = serde_json::to_vec(&body).unwrap();
    let response = core.handle(&Request { method, path, query, body: &body });
    (response.status, serde_json::from_slice(&response.body).unwrap_or(Value::Null))
}

fn range(core: &Core, id: &str, revision: &str, range: &str) -> Response {
    core.handle_with_range(
        &Request {
            method: "GET",
            path: &format!("/api/books/{id}/file"),
            query: &format!("revision={revision}"),
            body: b"",
        },
        Some(range),
    )
}

fn named_fixture(path: &Path, marker: u8) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n".to_vec();
    bytes.extend(std::iter::repeat_n(marker, (1 << 20) + 128));
    bytes.extend_from_slice(b"\n%%EOF\n");
    fs::write(path, &bytes).unwrap();
    bytes
}

#[test]
fn local_pdf_import_ranges_retry_and_resume() {
    let profile = Profile::new();
    let folder = profile.0.join("books");
    fs::create_dir(&folder).unwrap();
    let guide = folder.join("guide.PDF");
    let bytes = named_fixture(&guide, b'g');
    let bad = folder.join("invalid.pdf");
    named_fixture(&bad, b'b');
    fs::write(folder.join("empty.pdf"), b"").unwrap();
    let core = profile.open();

    let scanned = core.store.add_folder(&folder).unwrap();
    assert_eq!(scanned.added, 2);
    assert_eq!(scanned.failed.len(), 1);
    assert!(scanned.failed[0].1.contains("empty"));
    let id = core.store.add_file(&guide, None).unwrap();
    let bad_id = core.store.add_file(&bad, None).unwrap();
    assert_eq!(core.store.books().len(), 2);
    let path = format!("/api/books/{id}");
    assert_eq!(call(&core, "GET", &path, Value::Null).1["pdfImport"]["state"], "pending");
    assert_eq!(call(&core, "GET", &format!("{path}/pages"), Value::Null).0, 409);
    let (_, job) = call(&core, "POST", "/api/local/pdf/claim", json!({"prefer": id}));
    assert_eq!(job["id"], id);
    assert_eq!(call(&core, "POST", "/api/local/pdf/claim", json!({"prefer": bad_id})).1["busy"], true);
    let revision = job["revision"].as_str().unwrap();
    let first = range(&core, &id, revision, "bytes=0-7");
    assert_eq!((first.status, first.mime.as_str(), first.body.as_slice()), (206, "application/pdf", &bytes[..8]));
    assert!(first.headers.contains(&("Content-Range", format!("bytes 0-7/{}", bytes.len()))));
    let last = range(&core, &id, revision, &format!("bytes={}-{}", bytes.len() - 6, bytes.len() + 10));
    assert_eq!((last.status, last.body.as_slice()), (206, b"%%EOF\n".as_slice()));
    assert_eq!(range(&core, &id, revision, "bytes=0-1048576").status, 416);
    assert_eq!(range(&core, &id, "old revision", "bytes=0-7").status, 409);
    let complete = "/api/local/pdf/complete";
    let ready = json!({"status": "ready", "title": "Microsoft Word - document.docx", "pages": [
        {"width": 432, "height": 648}, {"width": 960, "height": 800}
    ]});
    assert_eq!(call(&core, "POST", complete, json!({"token": job["token"], "result": ready})).0, 204);
    let (_, bad_job) = call(&core, "POST", "/api/local/pdf/claim", json!({}));
    assert_eq!(bad_job["id"], bad_id);
    assert_eq!(call(&core, "POST", complete, json!({"token": job["token"], "result": ready})).0, 409);
    assert_eq!(
        call(
            &core,
            "POST",
            complete,
            json!({"token": bad_job["token"], "result": {
                "status": "failed", "message": "This PDF is damaged.",
            }})
        )
        .0,
        204
    );
    assert_eq!(call(&core, "GET", &format!("/api/books/{bad_id}/pages"), Value::Null).0, 422);
    assert_eq!(call(&core, "POST", &format!("/api/local/pdf/{bad_id}/retry"), Value::Null).0, 200);
    assert_eq!(call(&core, "GET", &format!("/api/books/{bad_id}"), Value::Null).1["pdfImport"]["state"], "pending");
    let (_, pages) = call(&core, "GET", &format!("{path}/pages"), Value::Null);
    assert_eq!(pages["pages"][1], json!({"index": 1, "width": 960, "height": 800, "spread": true}));
    assert_eq!(call(&core, "GET", &format!("{path}/pages/0"), Value::Null).0, 404);
    let locator = json!({"href": "publication.pdf", "type": "application/pdf",
        "locations": {"position": 2, "fragments": ["page=2"], "totalProgression": 1.0}});
    assert_eq!(
        call(&core, "PUT", &format!("{path}/progress"), json!({"locator": locator, "totalProgression": 1.0})).0,
        200
    );
    drop(core);

    let reopened = profile.open();
    let (_, detail) = call(&reopened, "GET", &path, Value::Null);
    assert_eq!(detail["format"], "pdf");
    assert_eq!(detail["title"], "guide");
    assert_eq!(detail["pageCount"], 2);
    assert_eq!(detail["state"]["locator"], locator);
    assert_eq!(detail["cover"], Value::Null);
    let moved = folder.join("Moved guide.pdf");
    fs::rename(&guide, &moved).unwrap();
    assert_eq!(reopened.store.add_file(&moved, None).unwrap(), id);
    assert_eq!(call(&reopened, "GET", &path, Value::Null).1["title"], "Moved guide");
    fs::write(&moved, b"%PDF-1.4\nchanged").unwrap();
    assert_eq!(range(&reopened, &id, revision, "bytes=0-7").status, 409);
    fs::remove_file(moved).unwrap();
    assert_eq!(range(&reopened, &id, revision, "bytes=0-7").status, 404);
}
