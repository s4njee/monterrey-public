//! The local API: the subset of the server's `/api` (server/api/openapi.yaml)
//! that the web app uses for reading, answered from the local library. The
//! response shapes follow server/internal/httpapi so `web/` runs unchanged.
//!
//! Desktop additions live under `/api/local/` (folders, adding files).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::comic::Comic;
use crate::epub::Epub;
use crate::images::{PAGE_WIDTH_STEP, resize_jpeg};
use crate::model::{Book, Kind, TocEntry};
use crate::pdf::{self, Queue};
use crate::server::{Change, MemorySecrets, Secrets, Server, remote_as_book};
use crate::store::{BookState, Progress, Store, author_sort};
use crate::util::{mime_for, now_ms, percent_decode, query_pairs, strip_markup};

/// The one local user the web app signs in as.
const USER_ID: i64 = 1;

pub struct Request<'a> {
    pub method: &'a str,
    /// Path without the query, still percent-encoded.
    pub path: &'a str,
    pub query: &'a str,
    pub body: &'a [u8],
}

pub struct Response {
    pub status: u16,
    pub mime: String,
    pub body: Vec<u8>,
    pub cache: Option<&'static str>,
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    pub fn bytes(mime: &str, body: Vec<u8>) -> Self {
        Self { status: 200, mime: mime.into(), body, cache: None, headers: Vec::new() }
    }
    pub fn json(value: &Value) -> Self {
        Self::bytes("application/json", serde_json::to_vec(value).unwrap_or_default())
    }
    pub fn error(status: u16, message: &str) -> Self {
        Self { status, ..Self::json(&json!({"error": message})) }
    }
    pub fn no_content() -> Self {
        Self { status: 204, ..Self::bytes("text/plain", Vec::new()) }
    }
    pub(crate) fn with_header(mut self, name: &'static str, value: impl ToString) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }
    pub(crate) fn cached(mut self, policy: &'static str) -> Self {
        self.cache = Some(policy);
        self
    }
    pub(crate) fn no_store(self) -> Self {
        self.cached("no-store")
    }
}

/// The library and everything opened from it.
pub struct Core {
    pub store: Store,
    pub server: Server,
    epubs: Mutex<HashMap<String, Arc<Epub>>>,
    comics: Mutex<HashMap<String, Arc<Comic>>>,
    pub(crate) pdf_queue: Mutex<Queue>,
}

impl Core {
    /// A core that keeps a server sign-in in memory only (tests and tools).
    pub fn new(store: Store) -> Self {
        Self::with_secrets(store, Box::new(MemorySecrets::default()))
    }

    /// `secrets` holds the server's device token (the OS keychain in the app).
    pub fn with_secrets(store: Store, secrets: Box<dyn Secrets>) -> Self {
        let server = Server::open(store.data_dir(), secrets);
        Self { store, server, epubs: Mutex::default(), comics: Mutex::default(), pdf_queue: Mutex::default() }
    }

    /// A book on this computer (under its server id when linked), else one on
    /// the signed-in server.
    pub fn book(&self, id: &str) -> Option<Book> {
        self.store
            .book(id)
            .map(Book::presented)
            .or_else(|| self.server.remote_book(id).map(|rb| remote_as_book(id, &rb)))
    }

    /// Local books, then the server's books that aren't on this computer.
    pub fn all_books(&self) -> Vec<Book> {
        let mut books: Vec<Book> = self.store.books().into_iter().map(Book::presented).collect();
        let local: std::collections::HashSet<String> = books.iter().map(|b| b.id.clone()).collect();
        for (id, rb) in self.server.remote_books() {
            if !local.contains(&id) {
                books.push(remote_as_book(&id, &rb));
            }
        }
        books
    }

    fn epub(&self, book: &Book) -> Result<Arc<Epub>, String> {
        let mut open = self.epubs.lock().map_err(|e| e.to_string())?;
        if let Some(e) = open.get(&book.id) {
            return Ok(e.clone());
        }
        let epub = Arc::new(Epub::open(&book.path)?);
        if open.len() > 8 {
            open.clear();
        }
        open.insert(book.id.clone(), epub.clone());
        Ok(epub)
    }

    fn comic(&self, book: &Book) -> Result<Arc<Comic>, String> {
        let mut open = self.comics.lock().map_err(|e| e.to_string())?;
        if let Some(c) = open.get(&book.id) {
            return Ok(c.clone());
        }
        let names = book.pages.iter().map(|p| p.name.clone()).collect();
        let cache = self.store.cache_dir().join("rar").join(&book.id);
        let comic = Arc::new(Comic::open(&book.path, book.kind, names, &cache)?);
        if open.len() > 4 {
            open.clear();
        }
        open.insert(book.id.clone(), comic.clone());
        Ok(comic)
    }

    /// Answers one request.
    pub fn handle(&self, req: &Request) -> Response {
        self.handle_with_range(req, None)
    }

    /// The desktop scheme forwards the Range header for local PDF reads.
    pub fn handle_with_range(&self, req: &Request, range: Option<&str>) -> Response {
        let segments: Vec<String> = req.path.trim_start_matches('/').split('/').map(percent_decode).collect();
        let s: Vec<&str> = segments.iter().map(String::as_str).collect();
        let q = query_pairs(req.query);
        let body = || serde_json::from_slice::<Value>(req.body).unwrap_or(Value::Null);
        match (req.method, s.as_slice()) {
            ("GET", ["api", "setup"]) => Response::json(&json!({"needsSetup": false})),
            ("GET", ["api", "info"]) => Response::json(&json!({"name": "Monterrey Desktop", "desktop": true})),
            ("GET", ["api", "me"]) => Response::json(&json!({"user": local_user()})),
            ("GET", ["api", "me", "settings"]) => self.get_settings(),
            ("PUT", ["api", "me", "settings"]) => self.put_settings(body()),
            ("POST", ["api", "me", "reading-speed"]) => self.reading_speed(body()),
            ("GET", ["api", "collections"]) => self.collections(),
            ("GET", ["api", "home"]) => self.home(),
            ("GET", ["api", "books"]) => self.list_books(&q),
            ("GET", ["api", "books", id]) => self.with_book(id, |b| self.detail(b)),
            ("PUT", ["api", "books", id, "state"]) => self.with_book(id, |b| self.set_state(b, body())),
            ("GET", ["api", "books", id, "progress"]) => self.with_book(id, |b| self.get_progress(b)),
            ("PUT", ["api", "books", id, "progress"]) => self.with_book(id, |b| self.set_progress(b, body())),
            ("GET", ["api", "books", id, "highlights"]) => self.with_book(id, |b| {
                Response::json(&serde_json::to_value(self.store.highlights(&b.id)).unwrap_or_default())
                    .cached("no-store")
            }),
            ("PUT", ["api", "books", id, "highlights", hid]) => {
                self.with_book(id, |b| self.put_highlight(b, hid, body()))
            }
            ("PUT", ["api", "books", id, "collection"]) => self.with_book(id, |b| self.set_collection(b, body())),
            ("GET", ["api", "books", id, "cover"]) => self.with_book(id, |b| {
                let size = q.get("size").map_or("sm", String::as_str);
                if b.remote && (size == "sm" || size == "md") {
                    self.remote_cover(b, size)
                } else {
                    self.cover(b, size)
                }
            }),
            // A book only on the server is read through the server.
            ("GET", ["api", "books", id, "pages" | "search" | "pub", ..]) if self.is_remote(id) => {
                self.proxy(req.path, req.query)
            }
            ("GET", ["api", "books", id, "pages"]) => self.with_book(id, |b| self.pages(b)),
            ("GET", ["api", "books", id, "file"]) => self.pdf_file(id, range, q.get("revision").map(String::as_str)),
            ("GET", ["api", "books", id, "file", "status"]) => {
                self.pdf_file_status(id, q.get("revision").map(String::as_str))
            }
            ("GET", ["api", "books", id, "pages", n]) => self.with_book(id, |b| self.page(b, n, q.get("w"))),
            ("GET", ["api", "books", id, "search"]) => self.with_book(id, |b| self.search(b, &q)),
            ("GET", ["api", "books", id, "pub", rest @ ..]) => {
                self.with_book(id, |b| self.publication(b, &rest.join("/")))
            }
            ("GET", ["api", "local"]) => self.local_info(),
            ("POST", ["api", "local", "files"]) => self.add_files(body()),
            ("POST", ["api", "local", "pdf", "claim"]) => self.claim_pdf(body()),
            ("POST", ["api", "local", "pdf", action @ ("complete" | "renew" | "release")]) => {
                self.update_pdf_job(action, body())
            }
            ("POST", ["api", "local", "pdf", id, "retry"]) => self.retry_pdf(id),
            ("POST", ["api", "local", "folders"]) => self.add_folder(body()),
            ("DELETE", ["api", "local", "folders"]) => {
                if let Some(path) = q.get("path") {
                    self.store.remove_folder(Path::new(path));
                }
                self.local_info()
            }
            ("GET", ["api", "local", "server"]) => self.server_status(),
            ("GET", ["api", "local", "server", "discover"]) => self.discover(),
            ("POST", ["api", "local", "server", "sign-in"]) => self.sign_in(body()),
            ("POST", ["api", "local", "server", "sign-out"]) => self.sign_out(),
            ("POST", ["api", "local", "server", "sync"]) => self.sync_request(),
            ("POST", ["api", "local", "server", "downloads"]) => self.download(body()),
            ("DELETE", ["api", "local", "server", "downloads", id]) => self.remove_download(id),
            ("POST", ["api", "local", "rescan"]) => {
                let reports: Vec<Value> =
                    self.store.folders().iter().map(|f| report_json(f, &self.store.scan_folder(f))).collect();
                Response::json(&json!({"folders": reports}))
            }
            (_, ["api", ..]) => Response::error(404, "not available in Monterrey Desktop"),
            _ => Response::error(404, "not found"),
        }
    }

    fn is_remote(&self, id: &str) -> bool {
        self.store.book(id).is_none() && self.server.on_server(id)
    }

    fn with_book(&self, id: &str, f: impl FnOnce(&Book) -> Response) -> Response {
        match self.book(id) {
            Some(b) => f(&b),
            None => Response::error(404, "book not found"),
        }
    }

    // --- settings -------------------------------------------------------------

    fn get_settings(&self) -> Response {
        let s = self.store.settings().unwrap_or_default();
        let settings = if s.settings.is_object() { s.settings } else { json!({}) };
        Response::json(&json!({"settings": settings, "version": 2, "updatedAt": s.updated_at})).cached("no-store")
    }

    fn put_settings(&self, body: Value) -> Response {
        let Some(settings) = body.get("settings").filter(|s| s.is_object()) else {
            return Response::error(400, "settings must be an object");
        };
        let updated_at = body["updatedAt"].as_i64().unwrap_or_else(now_ms);
        self.store.put_settings(settings.clone(), updated_at);
        self.server.wake(false);
        self.get_settings()
    }

    fn reading_speed(&self, body: Value) -> Response {
        let samples: Vec<f64> = body["samples"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        let (words, seconds) = (s["words"].as_f64()?, s["seconds"].as_f64()?);
                        let wpm = words / (seconds / 60.0);
                        ((3.0..=300.0).contains(&seconds) && words > 0.0 && (60.0..=1200.0).contains(&wpm))
                            .then_some(wpm)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !samples.is_empty() {
            self.server.add_speed_samples(json!({"samples": body["samples"]}));
        }
        let (speed, n) = self.store.add_speed_samples(&samples);
        Response::json(&json!({"accepted": samples.len(), "wordsPerMinute": speed.round(), "samples": n}))
    }

    // --- library ----------------------------------------------------------------

    pub(crate) fn summarize(&self, b: &Book, st: &BookState) -> Value {
        let progress = st.progress.as_ref();
        let mut state = json!({"totalProgression": progress.map_or(0.0, |p| p.total_progression)});
        if !st.status.is_empty() {
            state["status"] = json!(st.status);
        }
        if let Some(at) = st.last_opened_at {
            state["lastOpenedAt"] = json!(at / 1000);
        }
        if let Some(p) = progress.filter(|p| !p.locator.is_null()) {
            state["locator"] = p.locator.clone();
        }
        let v = radix36(b.updated_at);
        let mut out = json!({
            "id": b.id, "format": b.kind.format(), "title": b.title, "authors": b.authors,
            "pageCount": b.page_count, "readingDirection": b.reading_direction, "libraryId": 0,
            "cover": if b.has_cover { json!({
                "small": format!("/api/books/{}/cover?size=sm&v={v}", b.id),
                "medium": format!("/api/books/{}/cover?size=md&v={v}", b.id),
            }) } else { Value::Null },
            "state": state,
        });
        if !b.subtitle.is_empty() {
            out["subtitle"] = json!(b.subtitle);
        }
        if !b.series.is_empty() {
            out["series"] = json!(b.series);
        }
        if let Some(i) = b.series_index {
            out["seriesIndex"] = json!(i);
        }
        if let Some(y) = b.year {
            out["year"] = json!(y);
        }
        if b.kind == Kind::Pdf && !b.remote {
            if let Some(error) = &b.pdf_error {
                out["pdfImport"] = json!({"state": "failed", "message": error});
            } else if b.pdf_pending() {
                out["pdfImport"] = json!({"state": "pending"});
            }
        }
        out
    }

    fn list_books(&self, q: &HashMap<String, String>) -> Response {
        let status = q.get("status").map(String::as_str).unwrap_or("");
        if !["", "reading", "want", "finished"].contains(&status) {
            return Response::error(400, "status must be reading, want or finished");
        }
        let sort = q.get("sort").map(String::as_str).unwrap_or("");
        if !["", "recent", "added", "title", "author", "progress"].contains(&sort) {
            return Response::error(400, "sort must be recent, added, title, author or progress");
        }
        let limit = q.get("limit").and_then(|l| l.parse::<usize>().ok()).unwrap_or(50).clamp(1, 500);
        let offset = q.get("cursor").and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
        let collection = q.get("collection").filter(|c| !c.is_empty());
        let in_collection = collection.and_then(|c| self.store.collections().get(c.as_str()).cloned());
        let words: Vec<String> =
            q.get("q").map(|t| t.to_lowercase().split_whitespace().map(String::from).collect()).unwrap_or_default();
        // Desktop: "computer" (files here, downloads included) or "server".
        let source = q.get("source").map(String::as_str).unwrap_or("");
        if !["", "computer", "server"].contains(&source) {
            return Response::error(400, "source must be computer or server");
        }

        let mut rows: Vec<(Book, BookState)> = self
            .all_books()
            .into_iter()
            .filter(|b| match source {
                "computer" => !b.remote,
                "server" => b.remote || self.server.on_server(&b.id),
                _ => true,
            })
            .map(|b| {
                let st = self.store.state(&b.id);
                (b, st)
            })
            .filter(|(_, st)| status.is_empty() || st.status == status)
            .filter(|(b, _)| collection.is_none() || in_collection.as_ref().is_some_and(|c| c.contains_key(&b.id)))
            .filter(|(b, _)| {
                let hay = format!("{} {} {} {}", b.title, b.subtitle, b.authors.join(" "), b.series).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect();
        let title_key =
            |b: &Book| if b.sort_title.is_empty() { b.title.to_lowercase() } else { b.sort_title.to_lowercase() };
        match sort {
            "added" => {
                rows.sort_by(|(a, _), (b, _)| b.added_at.cmp(&a.added_at).then_with(|| title_key(a).cmp(&title_key(b))))
            }
            "title" => rows.sort_by_key(|(b, _)| title_key(b)),
            "author" => rows.sort_by(|(a, _), (b, _)| {
                author_sort(a)
                    .to_lowercase()
                    .cmp(&author_sort(b).to_lowercase())
                    .then_with(|| a.series.to_lowercase().cmp(&b.series.to_lowercase()))
                    .then_with(|| a.series_index.unwrap_or(0.0).total_cmp(&b.series_index.unwrap_or(0.0)))
                    .then_with(|| title_key(a).cmp(&title_key(b)))
            }),
            "progress" => rows.sort_by(|(a, sa), (b, sb)| {
                let p = |s: &BookState| s.progress.as_ref().map_or(0.0, |p| p.total_progression);
                p(sb).total_cmp(&p(sa)).then_with(|| title_key(a).cmp(&title_key(b)))
            }),
            _ => rows.sort_by(|(a, sa), (b, sb)| {
                sb.last_opened_at
                    .unwrap_or(0)
                    .cmp(&sa.last_opened_at.unwrap_or(0))
                    .then_with(|| b.added_at.cmp(&a.added_at))
                    .then_with(|| title_key(a).cmp(&title_key(b)))
            }),
        }
        let total = rows.len();
        let items: Vec<Value> = rows.iter().skip(offset).take(limit).map(|(b, st)| self.summarize(b, st)).collect();
        let next = if offset + limit < total { (offset + limit).to_string() } else { String::new() };
        Response::json(&json!({"items": items, "total": total, "nextCursor": next})).cached("no-store")
    }

    fn home(&self) -> Response {
        let books = self.all_books();
        let mut counts = json!({"reading": 0, "want": 0, "finished": 0});
        let mut current: Option<(&Book, BookState)> = None;
        for b in &books {
            let st = self.store.state(&b.id);
            if let Some(n) = counts.get_mut(&st.status).and_then(|n| n.as_i64()) {
                counts[&st.status] = json!(n + 1);
            }
            if st.last_opened_at.is_some()
                && st.status != "finished"
                && current.as_ref().is_none_or(|(_, c)| st.last_opened_at > c.last_opened_at)
            {
                current = Some((b, st));
            }
        }
        let shelf = self.list_books(&HashMap::from([("sort".into(), "recent".into()), ("limit".into(), "24".into())]));
        let shelf: Value = serde_json::from_slice(&shelf.body).unwrap_or_default();
        let continue_reading = match current {
            Some((b, st)) => {
                let (chapter, minutes) = chapter_progress(b, &st, self.store.reading_speed());
                json!({"book": self.summarize(b, &st), "chapter": chapter, "minutesLeftInChapter": minutes})
            }
            None => Value::Null,
        };
        Response::json(&json!({
            "continueReading": continue_reading, "shelf": shelf["items"], "counts": counts, "total": books.len(),
        }))
        .cached("no-store")
    }

    fn collections(&self) -> Response {
        let list: Vec<Value> =
            self.store.collections().iter().map(|(name, books)| json!({"name": name, "books": books.len()})).collect();
        Response::json(&Value::Array(list)).cached("no-store")
    }

    fn detail(&self, b: &Book) -> Response {
        if b.remote {
            return self.remote_detail(b);
        }
        let st = self.store.state(&b.id);
        let mut d = self.summarize(b, &st);
        let highlights = st.highlights.values().filter(|h| !h.value["deleted"].as_bool().unwrap_or(false)).count();
        let server = self.server.account().map(|a| a.name).unwrap_or_default();
        let on_server = self.server.on_server(&b.id);
        let downloaded = b.folder.as_deref() == Some(self.server.downloads_dir());
        let library = if downloaded {
            format!("Downloaded from {}", if server.is_empty() { "a server" } else { &server })
        } else {
            b.folder
                .as_ref()
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Opened files".into())
        };
        let extra = json!({
            "description": b.description, "language": b.language, "publisher": b.publisher,
            "identifiers": b.identifiers, "wordCount": b.word_count,
            "contents": contents(b, &st),
            "minutesLeft": minutes_left(b, &st, self.store.reading_speed()),
            "highlights": highlights,
            "file": {
                "name": b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "size": b.size, "library": library, "path": b.path,
            },
            "links": match b.kind {
                Kind::Epub => json!({"manifest": format!("/api/books/{}/pub/manifest.json", b.id)}),
                Kind::Pdf => json!({
                    "pages": format!("/api/books/{}/pages", b.id),
                    "file": format!("/api/books/{}/file", b.id),
                }),
                _ => json!({"pages": format!("/api/books/{}/pages", b.id)}),
            },
            "desktop": {"local": true, "server": on_server, "downloaded": downloaded, "serverName": server},
        });
        if let (Some(d), Some(extra)) = (d.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                if !(v.is_string() && v.as_str() == Some("")) {
                    d.insert(k.clone(), v.clone());
                }
            }
        }
        Response::json(&d).cached("no-store")
    }

    fn set_state(&self, b: &Book, body: Value) -> Response {
        let status = match body.get("status") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if ["", "reading", "want", "finished"].contains(&s.as_str()) => Some(s.as_str()),
            _ => return Response::error(400, "status must be reading, want, finished or empty"),
        };
        let opened = body["opened"].as_bool().unwrap_or(false);
        let at = body["updatedAt"].as_i64().filter(|t| *t > 0).unwrap_or_else(now_ms);
        let st = self.store.set_status(&b.id, status, opened, at);
        if let Some(status) = status.filter(|_| st.status_updated_at == at) {
            self.server.enqueue(Change::new("status", &b.id, "", at, json!({"status": status})));
        }
        if opened && st.last_opened_at == Some(at) {
            self.server.enqueue(Change::new("opened", &b.id, "", at, json!({"opened": true})));
        }
        Response::json(&json!({
            "status": st.status, "statusUpdatedAt": st.status_updated_at,
            "lastOpenedAt": st.last_opened_at.map(|t| t / 1000), "openedUpdatedAt": st.last_opened_at.unwrap_or(0),
        }))
    }

    fn get_progress(&self, b: &Book) -> Response {
        let p = self.store.state(&b.id).progress;
        Response::json(&progress_json(p.as_ref())).cached("no-store")
    }

    fn set_progress(&self, b: &Book, body: Value) -> Response {
        let total = body["totalProgression"].as_f64();
        if !body["locator"].is_object()
            || body["locator"]["href"].as_str().is_none_or(str::is_empty)
            || total.is_none_or(|t| !(0.0..=1.0).contains(&t))
        {
            return Response::error(400, "a valid Locator and totalProgression between 0 and 1 are required");
        }
        let at = body["updatedAt"].as_i64().filter(|t| *t > 0).unwrap_or_else(now_ms);
        let saved = self.store.set_progress(
            &b.id,
            Progress {
                locator: body["locator"].clone(),
                total_progression: total.unwrap_or(0.0),
                progress_updated_at: at,
                device_name: String::new(),
            },
        );
        // Queued only when this write won (an older position from the page loses).
        if saved.device_name.is_empty() && saved.progress_updated_at == at {
            self.server.enqueue(Change::new(
                "progress",
                &b.id,
                "",
                saved.progress_updated_at,
                json!({"locator": saved.locator, "totalProgression": saved.total_progression}),
            ));
        }
        Response::json(&progress_json(Some(&saved)))
    }

    fn put_highlight(&self, b: &Book, id: &str, body: Value) -> Response {
        let valid_id =
            !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if b.kind != Kind::Epub || !valid_id {
            return Response::error(400, "a valid EPUB highlight id is required");
        }
        let deleted = body["deleted"].as_bool().unwrap_or(false);
        let mut value = json!({"deleted": deleted});
        if !deleted {
            let color = body["color"].as_str().filter(|c| !c.is_empty()).unwrap_or("paper");
            if !["paper", "rose", "sage", "lavender"].contains(&color) {
                return Response::error(400, "unknown highlight color");
            }
            let note = body["note"].as_str().unwrap_or("");
            if body["locator"]["text"]["highlight"].as_str().is_none_or(str::is_empty) || note.len() > 16000 {
                return Response::error(
                    400,
                    "a highlight needs a Locator with selected text and a note of at most 16000 bytes",
                );
            }
            value["locator"] = body["locator"].clone();
            value["color"] = json!(color);
            value["note"] = json!(note);
        }
        let at = body["updatedAt"].as_i64().unwrap_or_else(now_ms);
        let item = self.store.put_highlight(&b.id, id, at, value);
        if item.updated_at == at {
            self.server.enqueue(Change::new("highlight", &b.id, id, at, item.value.clone()));
        }
        Response::json(&serde_json::to_value(item).unwrap_or_default())
    }

    fn set_collection(&self, b: &Book, body: Value) -> Response {
        let name = body["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Response::error(400, "collection name must be 1 to 80 characters with no control characters");
        }
        let deleted = body["deleted"].as_bool().unwrap_or(false);
        let at = body["updatedAt"].as_i64().unwrap_or_else(now_ms);
        self.store.set_collection(&b.id, &name, deleted, at);
        self.server.enqueue(Change::new("collection", &b.id, &name, at, json!({"deleted": deleted})));
        let st = self.store.state(&b.id);
        Response::json(&json!({
            "bookId": b.id, "kind": "collection", "id": name, "updatedAt": at,
            "value": if deleted { json!({"deleted": true}) } else { json!({"deleted": false, "book": self.summarize(b, &st)}) },
        }))
    }

    // --- files ------------------------------------------------------------------

    fn cover(&self, b: &Book, size: &str) -> Response {
        if size != "sm" && size != "md" {
            return Response::error(400, "size must be sm or md");
        }
        match std::fs::read(self.store.cover_path(&b.local_id, size)) {
            Ok(body) => Response::bytes("image/jpeg", body).cached("max-age=31536000, immutable"),
            Err(_) => Response::error(404, "no cover"),
        }
    }

    fn pages(&self, b: &Book) -> Response {
        if b.kind == Kind::Epub {
            return Response::error(400, "Pages are only available for comics and PDFs.");
        }
        if b.kind == Kind::Pdf {
            if let Some(error) = &b.pdf_error {
                return Response::error(422, error);
            }
            if b.pdf_pending() {
                return Response::error(409, "This PDF is still being inspected.");
            }
            let pages: Vec<Value> = b
                .pages
                .iter()
                .enumerate()
                .map(|(index, page)| {
                    json!({
                        "index": index, "width": page.width, "height": page.height, "spread": page.spread(),
                    })
                })
                .collect();
            return Response::json(&json!({
                "readingDirection": "ltr", "pages": pages,
                "localPdf": {"size": b.size, "revision": pdf::revision(b)},
            }))
            .no_store();
        }
        let pages: Vec<Value> = b
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                json!({
                    "index": i, "href": p.name, "width": p.width, "height": p.height, "spread": p.spread(),
                    "url": format!("/api/books/{}/pages/{i}", b.id),
                })
            })
            .collect();
        Response::json(&json!({"readingDirection": b.reading_direction, "pages": pages}))
    }

    /// One comic page, scaled down to ?w= when it's wider (JPEG, cached on disk).
    fn page(&self, b: &Book, n: &str, w: Option<&String>) -> Response {
        let Some(n) = n.parse::<usize>().ok().filter(|n| *n < b.pages.len() && b.kind.is_comic()) else {
            return Response::error(404, "no such page");
        };
        let width = match w.map(|w| w.parse::<u32>()) {
            None => 0,
            Some(Ok(w)) if w > 0 => (w.div_ceil(PAGE_WIDTH_STEP) * PAGE_WIDTH_STEP).min(4096),
            Some(_) => return Response::error(400, "w must be a positive integer"),
        };
        let page = &b.pages[n];
        let small_enough = width == 0 || (page.width > 0 && width >= page.width);
        let cached =
            self.store.cache_dir().join("pages").join(&b.id).join(format!("{}-{n}-{width}.jpg", &b.fingerprint[..12]));
        if !small_enough && let Ok(body) = std::fs::read(&cached) {
            return Response::bytes("image/jpeg", body).cached("max-age=86400");
        }
        let comic = match self.comic(b) {
            Ok(c) => c,
            Err(e) => return Response::error(422, &e),
        };
        let Some((name, data)) = comic.page(n) else { return Response::error(404, "page is not available") };
        if !small_enough && let Some(jpeg) = resize_jpeg(&data, width) {
            if std::fs::create_dir_all(cached.parent().unwrap_or(Path::new("."))).is_ok() {
                let tmp = cached.with_extension("tmp");
                if std::fs::write(&tmp, &jpeg).is_ok() {
                    let _ = std::fs::rename(&tmp, &cached);
                }
            }
            return Response::bytes("image/jpeg", jpeg).cached("max-age=86400");
        }
        Response::bytes(mime_for(&name), data).cached("max-age=86400")
    }

    fn publication(&self, b: &Book, path: &str) -> Response {
        if b.kind != Kind::Epub {
            return Response::error(400, "only EPUBs are served as web publications");
        }
        let epub = match self.epub(b) {
            Ok(e) => e,
            Err(e) => return Response::error(422, &format!("cannot open publication: {e}")),
        };
        match path {
            "manifest.json" => {
                let mut m = epub.manifest.clone();
                if let Some(l) = m["links"].as_array_mut() {
                    l.push(json!({"rel": "self", "href": format!("/api/books/{}/pub/manifest.json", b.id), "type": "application/webpub+json"}))
                }
                Response::json(&m)
            }
            "~readium/positions.json" => Response::json(&epub.positions),
            href => match epub.read(href) {
                Some(body) => Response::bytes(mime_for(href), body),
                None => Response::error(404, "no such resource"),
            },
        }
    }

    /// Finds text in an EPUB, as the server's search: case-insensitive, with
    /// Locators carrying text context so the reader can jump to and mark hits.
    fn search(&self, b: &Book, q: &HashMap<String, String>) -> Response {
        let query = q.get("q").map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        if query.chars().count() < 2 || query.len() > 200 {
            return Response::error(400, "q must be 2–200 characters");
        }
        let limit = q.get("limit").and_then(|l| l.parse::<usize>().ok()).unwrap_or(100).clamp(1, 500);
        let epub = match self.epub(b) {
            Ok(e) => e,
            Err(e) => return Response::error(422, &e),
        };
        let st = self.store.state(&b.id);
        let chapters = contents(b, &st);
        let needle: Vec<char> = query.to_lowercase().chars().collect();
        let mut results = Vec::new();
        let mut total = 0;
        let mut start = 1usize;
        for (i, (href, markup)) in epub.documents().into_iter().enumerate() {
            let positions = b.spine.get(i).map_or(1, |s| s.positions);
            let text = strip_markup(&markup).split_whitespace().collect::<Vec<_>>().join(" ");
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let lower: Vec<char> = chars.iter().map(|(_, c)| c.to_lowercase().next().unwrap_or(*c)).collect();
            let mut k = 0;
            while k + needle.len() <= lower.len() {
                if lower[k..k + needle.len()] != needle[..] {
                    k += 1;
                    continue;
                }
                total += 1;
                if results.len() < limit {
                    let from = chars[k].0;
                    let to = chars.get(k + needle.len()).map_or(text.len(), |(o, _)| *o);
                    let progression = from as f64 / text.len().max(1) as f64;
                    let position = start + ((progression * positions as f64) as usize).min(positions.saturating_sub(1));
                    let total_progression =
                        ((start - 1) as f64 + progression * positions as f64) / b.page_count.max(1) as f64;
                    let chapter = chapters
                        .iter()
                        .rfind(|c| c["startPosition"].as_u64().unwrap_or(0) as usize <= position)
                        .and_then(|c| c["title"].as_str())
                        .unwrap_or("");
                    let mut result = json!({"locator": {
                        "href": href, "type": "application/xhtml+xml",
                        "locations": {"progression": progression, "position": position, "totalProgression": total_progression},
                        "text": {"before": tail(&text[..from], 60), "highlight": &text[from..to], "after": head(&text[to..], 60)},
                    }});
                    if !chapter.is_empty() {
                        result["chapter"] = json!(chapter);
                    }
                    results.push(result);
                }
                k += needle.len();
            }
            start += positions;
        }
        Response::json(&json!({"query": query, "results": results, "total": total, "truncated": total > results.len()}))
    }

    // --- desktop ----------------------------------------------------------------

    fn local_info(&self) -> Response {
        let books = self.store.books();
        let folders: Vec<Value> = self
            .store
            .folders()
            .iter()
            .map(|f| {
                let n = books.iter().filter(|b| b.folder.as_deref() == Some(f.as_path())).count();
                json!({"path": f, "name": f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "books": n})
            })
            .collect();
        let opened = books.iter().filter(|b| b.folder.is_none()).count();
        Response::json(&json!({"folders": folders, "openedFiles": opened, "books": books.len()})).cached("no-store")
    }

    /// Adds files by path: `{"paths": [...]}` → `{"ids": [...], "failed": [{path, error}]}`.
    pub fn add_files(&self, body: Value) -> Response {
        let paths: Vec<PathBuf> = body["paths"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p.as_str().map(PathBuf::from)).collect())
            .unwrap_or_default();
        let (ids, failed) = self.add_paths(&paths);
        let failed: Vec<Value> = failed.iter().map(|(p, e)| json!({"path": p, "error": e})).collect();
        Response::json(&json!({"ids": ids, "failed": failed}))
    }

    /// Adds files (and folders, as libraries). Returns the files' book ids and failures.
    pub fn add_paths(&self, paths: &[PathBuf]) -> (Vec<String>, Vec<(PathBuf, String)>) {
        let mut ids = Vec::new();
        let mut failed = Vec::new();
        for p in paths {
            if p.is_dir() {
                match self.store.add_folder(p) {
                    Ok(report) => failed.extend(report.failed),
                    Err(e) => failed.push((p.clone(), e)),
                }
                continue;
            }
            match self.store.add_file(p, None) {
                Ok(id) => ids.push(id),
                Err(e) => failed.push((p.clone(), e)),
            }
        }
        (ids, failed)
    }

    pub fn add_folder(&self, body: Value) -> Response {
        let Some(path) = body["path"].as_str() else { return Response::error(400, "path is required") };
        match self.store.add_folder(Path::new(path)) {
            Ok(report) => Response::json(&report_json(Path::new(path), &report)),
            Err(e) => Response::error(400, &e),
        }
    }
}

fn report_json(folder: &Path, r: &crate::store::ScanReport) -> Value {
    let failed: Vec<Value> = r.failed.iter().map(|(p, e)| json!({"path": p, "error": e})).collect();
    json!({"path": folder, "added": r.added, "updated": r.updated, "removed": r.removed, "failed": failed})
}

fn local_user() -> Value {
    json!({"id": USER_ID, "username": "You", "isAdmin": false, "disabled": false, "createdAt": 0, "libraryIds": []})
}

fn progress_json(p: Option<&Progress>) -> Value {
    match p {
        Some(p) if !p.locator.is_null() => json!({
            "locator": p.locator, "totalProgression": p.total_progression, "progressUpdatedAt": p.progress_updated_at,
            "deviceName": if p.device_name.is_empty() { "This computer" } else { &p.device_name },
        }),
        _ => json!({"totalProgression": 0, "progressUpdatedAt": 0}),
    }
}

fn radix36(mut n: i64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n <= 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn tail(s: &str, n: usize) -> &str {
    let count = s.chars().count();
    if count <= n { s } else { &s[s.char_indices().nth(count - n).map_or(0, |(i, _)| i)..] }
}

fn head(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

// --- contents, as server/internal/httpapi/books.go ------------------------------------

fn strip_fragment(href: &str) -> String {
    percent_decode(href.split('#').next().unwrap_or("").trim_start_matches('/'))
}

fn locator_position(locator: &Value) -> (usize, String, f64) {
    (
        locator["locations"]["position"].as_u64().unwrap_or(0) as usize,
        locator["href"].as_str().unwrap_or("").to_string(),
        locator["locations"]["progression"].as_f64().unwrap_or(0.0),
    )
}

/// Maps the TOC onto reading positions: where each entry starts, how many
/// positions it spans, and whether the reader has passed it.
fn contents(b: &Book, st: &BookState) -> Vec<Value> {
    if b.kind != Kind::Epub || b.spine.is_empty() {
        return Vec::new();
    }
    let mut start: HashMap<String, usize> = HashMap::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut pos = 1;
    for s in &b.spine {
        start.insert(strip_fragment(&s.href), pos);
        count.insert(strip_fragment(&s.href), s.positions);
        pos += s.positions;
    }
    let end = pos;
    let start_of = |e: &TocEntry| -> Option<usize> {
        let file = strip_fragment(&e.href);
        let mut p = *start.get(&file)?;
        let n = count.get(&file).copied().unwrap_or(0);
        if n > 0 && e.progression > 0.0 {
            p += ((e.progression * n as f64) as usize).min(n - 1);
        }
        Some(p)
    };

    // Unwrap an entry that holds several children and most of the book.
    let mut toc = b.toc.clone();
    for i in 0..toc.len() {
        let Some(p) = start_of(&toc[i]) else { continue };
        if toc[i].children.len() < 2 {
            continue;
        }
        let next = toc[i + 1..].iter().filter_map(&start_of).find(|q| *q > p).unwrap_or(end);
        if (next - p) as f64 > 0.5 * (end - 1) as f64 {
            let children = toc[i].children.clone();
            toc.splice(i..=i, children);
            break;
        }
    }

    let mut flat: Vec<(String, String, usize, usize)> = Vec::new(); // title, href, level, start
    fn walk(
        entries: &[TocEntry],
        level: usize,
        flat: &mut Vec<(String, String, usize, usize)>,
        start_of: &dyn Fn(&TocEntry) -> Option<usize>,
    ) {
        for e in entries {
            let Some(p) = start_of(e) else { continue };
            flat.push((e.title.clone(), e.href.clone(), level, p));
            if level < 1 {
                walk(&e.children, level + 1, flat, start_of);
            }
        }
    }
    walk(&toc, 0, &mut flat, &start_of);

    let progress = st.progress.as_ref();
    let mut current = progress.map(|p| locator_position(&p.locator).0).unwrap_or(0);
    if current == 0
        && let Some(p) = progress.filter(|p| p.total_progression > 0.0)
    {
        current = (p.total_progression * b.page_count as f64).ceil() as usize;
    }
    let mut out = Vec::with_capacity(flat.len());
    for i in 0..flat.len() {
        let (title, href, level, begin) = &flat[i];
        let next = flat[i + 1..].iter().find(|f| f.2 <= *level && f.3 > *begin).map_or(end, |f| f.3);
        let state = if current == 0 || current < *begin {
            "unread"
        } else if current >= next {
            "read"
        } else {
            "current"
        };
        out.push(json!({
            "title": title, "href": href, "level": level, "startPosition": begin,
            "pages": next.saturating_sub(*begin), "state": state,
        }));
    }
    out
}

fn minutes_left(b: &Book, st: &BookState, wpm: f64) -> i64 {
    if b.kind != Kind::Epub {
        return 0;
    }
    let done = st.progress.as_ref().map_or(0.0, |p| p.total_progression);
    (b.word_count as f64 * (1.0 - done) / wpm).ceil() as i64
}

fn chapter_progress(b: &Book, st: &BookState, wpm: f64) -> (String, i64) {
    let Some(p) = st.progress.as_ref() else { return (String::new(), 0) };
    let (_, href, progression) = locator_position(&p.locator);
    if href.is_empty() {
        return (String::new(), 0);
    }
    let mut minutes = 0;
    for s in &b.spine {
        if strip_fragment(&s.href) == strip_fragment(&href) {
            minutes = (s.words as f64 * (1.0 - progression) / wpm).ceil() as i64;
        }
    }
    let titles: Vec<String> = contents(b, st)
        .iter()
        .filter(|c| c["state"] == "current")
        .filter_map(|c| c["title"].as_str().map(String::from))
        .collect();
    (titles.join(" · "), minutes)
}

// The protocol handler serves requests from several threads.
const _: () = {
    const fn check<T: Send + Sync>() {}
    check::<Core>();
};
