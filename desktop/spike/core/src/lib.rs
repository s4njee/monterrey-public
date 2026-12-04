//! Shared core for the D0 spike (desktop/plan.md): opens EPUBs and comic
//! archives from disk and answers the same URLs the web reader's standalone
//! mode uses (`/spike/pubs/...`), so both prototypes can show the real
//! `EpubReader` and a comic viewer from local files.
//!
//! EPUB: container.xml → OPF → nav/NCX → a Readium Web Publication Manifest and
//! a positions list. Positions follow Readium's rule (and the server's
//! go-toolkit): one per 1,024 bytes of each reading-order file's *compressed*
//! size in the zip.
//!
//! Comics: CBZ via `zip`, CBR via `unrar`. RAR archives are often solid, so a
//! CBR is extracted once, in page order, to a cache folder in the background;
//! a page request waits only until that page is out.

pub mod bench;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde_json::{json, Value};

/// A response for the webview's custom protocol (or a tiny HTTP server).
pub struct Response {
    pub status: u16,
    pub mime: String,
    pub body: Vec<u8>,
}

impl Response {
    fn ok(mime: &str, body: Vec<u8>) -> Self {
        Self { status: 200, mime: mime.into(), body }
    }
    fn json(value: &Value) -> Self {
        Self::ok("application/json", serde_json::to_vec(value).unwrap_or_default())
    }
    fn not_found(what: &str) -> Self {
        Self { status: 404, mime: "text/plain".into(), body: format!("not found: {what}").into_bytes() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Epub,
    Cbz,
    Cbr,
}

#[derive(Clone, Debug)]
pub struct Book {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub kind: Kind,
}

/// The books given on the command line (files or folders), and what's been opened.
pub struct Library {
    pub books: Vec<Book>,
    web_dist: Option<PathBuf>,
    cache: PathBuf,
    epubs: Mutex<HashMap<String, Arc<Epub>>>,
    comics: Mutex<HashMap<String, Arc<Comic>>>,
}

impl Library {
    /// Scans files and folders (recursively) for EPUB, CBZ and CBR files.
    pub fn scan(paths: &[PathBuf], web_dist: Option<PathBuf>, cache: PathBuf) -> Self {
        let mut books = Vec::new();
        for p in paths {
            collect(p, &mut books, 0);
        }
        books.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Self { books, web_dist, cache, epubs: Mutex::default(), comics: Mutex::default() }
    }

    pub fn book(&self, id: &str) -> Option<&Book> {
        self.books.iter().find(|b| b.id == id)
    }

    /// Answers a request path (no scheme or host), e.g. `/spike/pubs/<id>/manifest.json`.
    pub fn serve(&self, raw_path: &str) -> Response {
        let path = raw_path.split(['?', '#']).next().unwrap_or("");
        let path = percent_decode(path);
        if path == "/spike/pubs/" || path == "/spike/pubs" {
            let list: Vec<Value> = self
                .books
                .iter()
                .filter(|b| b.kind == Kind::Epub)
                .map(|b| json!({"id": b.id, "path": b.path.display().to_string(), "title": b.title}))
                .collect();
            return Response::json(&Value::Array(list));
        }
        if let Some(rest) = path.strip_prefix("/spike/pubs/") {
            let (id, resource) = rest.split_once('/').unwrap_or((rest, ""));
            let Some(epub) = self.epub(id) else { return Response::not_found(id) };
            return match resource {
                "manifest.json" => Response::json(&epub.manifest),
                "~readium/positions.json" => Response::json(&epub.positions),
                href => match epub.read(href) {
                    Some(body) => Response::ok(mime_for(href), body),
                    None => Response::not_found(href),
                },
            };
        }
        if path == "/comics/" || path == "/comics" {
            let list: Vec<Value> = self
                .books
                .iter()
                .filter(|b| b.kind != Kind::Epub)
                .map(|b| json!({"id": b.id, "title": b.title}))
                .collect();
            return Response::json(&Value::Array(list));
        }
        if let Some(rest) = path.strip_prefix("/comics/") {
            let mut parts = rest.split('/');
            let (Some(id), what) = (parts.next(), parts.next()) else { return Response::not_found(rest) };
            let Some(comic) = self.comic(id) else { return Response::not_found(id) };
            return match (what, parts.next()) {
                (Some("pages.json"), _) => Response::json(&json!({"pages": comic.names.len()})),
                (Some("page"), Some(n)) => match n.parse::<usize>().ok().and_then(|n| comic.page(n)) {
                    Some((name, body)) => Response::ok(mime_for(&name), body),
                    None => Response::not_found(n),
                },
                _ => Response::not_found(rest),
            };
        }
        if path == "/comic.html" {
            return Response::ok("text/html", COMIC_PAGE.as_bytes().to_vec());
        }
        self.static_file(&path)
    }

    /// The built web app (web/dist), with the single-page-app fallback to index.html.
    fn static_file(&self, path: &str) -> Response {
        let Some(dist) = &self.web_dist else { return Response::not_found(path) };
        let rel = path.trim_start_matches('/');
        let file = dist.join(rel);
        if !rel.contains("..") && file.is_file() {
            if let Ok(body) = fs::read(&file) {
                return Response::ok(mime_for(rel), body);
            }
        }
        match fs::read(dist.join("index.html")) {
            Ok(body) => Response::ok("text/html", body),
            Err(_) => Response::not_found(path),
        }
    }

    pub fn epub(&self, id: &str) -> Option<Arc<Epub>> {
        let mut open = self.epubs.lock().ok()?;
        if let Some(e) = open.get(id) {
            return Some(e.clone());
        }
        let book = self.book(id)?;
        if book.kind != Kind::Epub {
            return None;
        }
        let epub = Arc::new(Epub::open(&book.path).map_err(|e| eprintln!("{}: {e}", book.path.display())).ok()?);
        open.insert(id.into(), epub.clone());
        Some(epub)
    }

    pub fn comic(&self, id: &str) -> Option<Arc<Comic>> {
        let mut open = self.comics.lock().ok()?;
        if let Some(c) = open.get(id) {
            return Some(c.clone());
        }
        let book = self.book(id)?;
        let comic = Arc::new(Comic::open(book, &self.cache).map_err(|e| eprintln!("{}: {e}", book.path.display())).ok()?);
        open.insert(id.into(), comic.clone());
        Some(comic)
    }
}

fn collect(path: &Path, books: &mut Vec<Book>, depth: usize) {
    if path.is_dir() {
        if depth > 6 {
            return;
        }
        if let Ok(entries) = fs::read_dir(path) {
            for e in entries.flatten() {
                if !e.file_name().to_string_lossy().starts_with('.') {
                    collect(&e.path(), books, depth + 1);
                }
            }
        }
        return;
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = match ext.as_str() {
        "epub" => Kind::Epub,
        "cbz" => Kind::Cbz,
        "cbr" => Kind::Cbr,
        _ => return,
    };
    let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    books.push(Book { id: short_hash(&path.to_string_lossy()), path: path.to_path_buf(), title, kind });
}

/// FNV-1a, enough for stable ids within one run.
fn short_hash(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:012x}", h & 0xffff_ffff_ffff)
}

// --- EPUB ------------------------------------------------------------------------

pub struct Epub {
    path: PathBuf,
    /// Readium Web Publication Manifest.
    pub manifest: Value,
    /// `{total, positions: [Locator]}`, as `~readium/positions.json`.
    pub positions: Value,
}

struct Item {
    href: String,
    media_type: String,
    properties: String,
}

impl Epub {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(File::open(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let container = read_entry(&mut zip, "META-INF/container.xml").ok_or("no META-INF/container.xml")?;
        let opf_path = attr_of_first(&container, b"rootfile", b"full-path").ok_or("no rootfile in container.xml")?;
        let opf = read_entry(&mut zip, &opf_path).ok_or("OPF missing")?;
        let opf_dir = parent_dir(&opf_path);

        // OPF: metadata, manifest items, spine.
        let mut items: HashMap<String, Item> = HashMap::new();
        let mut order: Vec<String> = Vec::new(); // spine idrefs
        let (mut title, mut author, mut language) = (String::new(), String::new(), String::new());
        let mut rtl = false;
        let mut ncx_id = None;
        let mut text_target: Option<&str> = None;
        let mut reader = Reader::from_str(&opf);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                    b"item" => {
                        let a = attrs(&e);
                        if let (Some(id), Some(href)) = (a.get("id"), a.get("href")) {
                            items.insert(
                                id.clone(),
                                Item {
                                    href: resolve(&opf_dir, href),
                                    media_type: a.get("media-type").cloned().unwrap_or_default(),
                                    properties: a.get("properties").cloned().unwrap_or_default(),
                                },
                            );
                        }
                    }
                    b"itemref" => {
                        // Readium keeps linear="no" items out of the reading order
                        // (they stay reachable as resources).
                        let a = attrs(&e);
                        if let Some(id) = a.get("idref").filter(|_| a.get("linear").is_none_or(|l| l != "no")) {
                            order.push(id.clone());
                        }
                    }
                    b"spine" => {
                        let a = attrs(&e);
                        rtl = a.get("page-progression-direction").is_some_and(|d| d == "rtl");
                        ncx_id = a.get("toc").cloned();
                    }
                    b"title" if title.is_empty() => text_target = Some("title"),
                    b"creator" if author.is_empty() => text_target = Some("creator"),
                    b"language" if language.is_empty() => text_target = Some("language"),
                    _ => {}
                },
                Ok(Event::Text(t)) => {
                    if let Some(target) = text_target {
                        let piece = t.decode().unwrap_or_default();
                        field(target, &mut title, &mut author, &mut language).push_str(&piece);
                    }
                }
                Ok(Event::GeneralRef(r)) => {
                    if let Some(target) = text_target {
                        field(target, &mut title, &mut author, &mut language).push_str(&entity(&r));
                    }
                }
                Ok(Event::End(_)) => text_target = None,
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }

        let (title, author, language) = (title.trim().to_string(), author.trim().to_string(), language.trim().to_string());

        // Reading order and positions (compressed size ÷ 1024, at least one).
        let mut reading_order = Vec::new();
        let mut in_order = std::collections::HashSet::new();
        let mut counts = Vec::new();
        for idref in &order {
            let Some(item) = items.get(idref) else { continue };
            let compressed = zip.by_name(&item.href).map(|f| f.compressed_size()).unwrap_or(0);
            counts.push(((compressed as f64 / 1024.0).ceil() as usize).max(1));
            in_order.insert(item.href.clone());
            reading_order.push(json!({"href": encode_href(&item.href), "type": item.media_type}));
        }
        let total: usize = counts.iter().sum();
        let mut positions = Vec::with_capacity(total);
        let mut n = 0;
        for (link, count) in reading_order.iter().zip(&counts) {
            for i in 0..*count {
                n += 1;
                positions.push(json!({
                    "href": link["href"], "type": link["type"],
                    "locations": {
                        "position": n,
                        "progression": i as f64 / *count as f64,
                        "totalProgression": (n - 1) as f64 / total.max(1) as f64,
                    },
                }));
            }
        }
        let resources: Vec<Value> = items
            .values()
            .filter(|i| !in_order.contains(&i.href))
            .map(|i| json!({"href": encode_href(&i.href), "type": i.media_type}))
            .collect();

        // Contents: the EPUB 3 nav document, else the EPUB 2 NCX.
        let nav = items.values().find(|i| i.properties.split_whitespace().any(|p| p == "nav"));
        let toc = match nav {
            Some(nav) => read_entry(&mut zip, &nav.href).map(|x| nav_toc(&x, &parent_dir(&nav.href))),
            // The spine's toc="…" names the NCX; without it, any NCX item will do.
            None => ncx_id
                .and_then(|id| items.get(&id))
                .or_else(|| items.values().find(|i| i.media_type == "application/x-dtbncx+xml"))
                .and_then(|ncx| read_entry(&mut zip, &ncx.href).map(|x| ncx_toc(&x, &parent_dir(&ncx.href)))),
        }
        .unwrap_or_default();

        let manifest = json!({
            "@context": "https://readium.org/webpub-manifest/context.jsonld",
            "metadata": {
                "conformsTo": "https://readium.org/webpub-manifest/profiles/epub",
                "title": if title.is_empty() { path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { title },
                "author": author,
                "language": language,
                "readingProgression": if rtl { "rtl" } else { "ltr" },
            },
            "links": [{"href": "~readium/positions.json", "type": "application/vnd.readium.position-list+json"}],
            "readingOrder": reading_order,
            "resources": resources,
            "toc": toc,
        });
        Ok(Self {
            path: path.to_path_buf(),
            manifest,
            positions: json!({"total": total, "positions": positions}),
        })
    }

    /// A file inside the EPUB by its (decoded) href.
    pub fn read(&self, href: &str) -> Option<Vec<u8>> {
        let mut zip = zip::ZipArchive::new(File::open(&self.path).ok()?).ok()?;
        let mut f = zip.by_name(href).ok()?;
        let mut body = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut body).ok()?;
        Some(body)
    }
}

fn read_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn attrs(e: &BytesStart) -> HashMap<String, String> {
    e.attributes()
        .flatten()
        .map(|a| {
            let key = String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned();
            let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
            (key, value)
        })
        .collect()
}

fn attr_of_first(xml: &str, tag: &[u8], attr: &[u8]) -> Option<String> {
    let attr = String::from_utf8_lossy(attr).into_owned();
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.local_name().as_ref() == tag => {
                return attrs(&e).get(&attr).cloned();
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// EPUB 3 nav: the `<nav epub:type="toc">` list, nested `ol > li > a`.
fn nav_toc(xhtml: &str, dir: &str) -> Vec<Value> {
    let mut reader = Reader::from_str(xhtml);
    let mut in_toc = 0usize; // nesting depth inside the toc nav
    let mut stack: Vec<Vec<Value>> = Vec::new();
    let mut current: Option<(String, String)> = None; // (href, text) of the open <a>/<span>
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.local_name().as_ref().to_vec();
                if name == b"nav" {
                    if in_toc > 0 || attrs(&e).get("type").is_some_and(|t| t.split_whitespace().any(|t| t == "toc")) {
                        in_toc += 1;
                    }
                } else if in_toc > 0 {
                    match name.as_slice() {
                        b"ol" => stack.push(Vec::new()),
                        b"a" | b"span" => {
                            let href = attrs(&e).get("href").map(|h| resolve(dir, h)).unwrap_or_default();
                            current = Some((href, String::new()));
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some((_, text)) = current.as_mut() {
                    text.push_str(&t.decode().unwrap_or_default());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, text)) = current.as_mut() {
                    text.push_str(&entity(&r));
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_vec();
                if in_toc == 0 {
                    continue;
                }
                match name.as_slice() {
                    b"nav" => {
                        in_toc -= 1;
                        if in_toc == 0 {
                            break;
                        }
                    }
                    b"a" | b"span" => {
                        if let (Some((href, text)), Some(top)) = (current.take(), stack.last_mut()) {
                            let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
                            top.push(json!({"href": encode_href(&href), "title": title}));
                        }
                    }
                    b"ol" => {
                        let children = stack.pop().unwrap_or_default();
                        match stack.last_mut().and_then(|top| top.last_mut()) {
                            Some(parent) => parent["children"] = Value::Array(children),
                            None => return children,
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    stack.into_iter().next().unwrap_or_default()
}

/// EPUB 2 NCX: nested navPoints with navLabel/text and content@src.
fn ncx_toc(xml: &str, dir: &str) -> Vec<Value> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<(Value, Vec<Value>)> = vec![(Value::Null, Vec::new())];
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"navPoint" => stack.push((json!({"href": "", "title": ""}), Vec::new())),
                b"text" if stack.len() > 1 => in_text = true,
                b"content" => set_ncx_src(&mut stack, &e, dir),
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"content" => set_ncx_src(&mut stack, &e, dir),
            Ok(Event::Text(t)) if in_text => append_title(&mut stack, &t.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(r)) if in_text => append_title(&mut stack, &entity(&r)),
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"text" => in_text = false,
                b"navPoint" if stack.len() > 1 => {
                    let (mut entry, children) = stack.pop().unwrap();
                    if !children.is_empty() {
                        entry["children"] = Value::Array(children);
                    }
                    stack.last_mut().unwrap().1.push(entry);
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    stack.into_iter().next().map(|(_, c)| c).unwrap_or_default()
}

fn append_title(stack: &mut [(Value, Vec<Value>)], piece: &str) {
    if let Some((entry, _)) = stack.last_mut() {
        let title = format!("{}{}", entry["title"].as_str().unwrap_or(""), piece);
        entry["title"] = Value::String(title.split_whitespace().collect::<Vec<_>>().join(" "));
    }
}

/// The OPF field a metadata element's text goes to.
fn field<'a>(target: &str, title: &'a mut String, author: &'a mut String, language: &'a mut String) -> &'a mut String {
    match target {
        "title" => title,
        "creator" => author,
        _ => language,
    }
}

/// An entity reference's text: the XML predefined entities and character references
/// (quick-xml reports `&amp;` and `&#8217;` as separate events from the text around them).
fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.decode().unwrap_or_default().as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        _ => "",
    }
    .to_string()
}

fn set_ncx_src(stack: &mut [(Value, Vec<Value>)], e: &BytesStart, dir: &str) {
    if let (Some((entry, _)), Some(src)) = (stack.last_mut(), attrs(e).get("src")) {
        entry["href"] = Value::String(encode_href(&resolve(dir, src)));
    }
}

fn parent_dir(path: &str) -> String {
    path.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default()
}

/// Joins an href to its document's folder, decoding %XX and resolving `..`.
fn resolve(dir: &str, href: &str) -> String {
    let (path, fragment) = href.split_once('#').map(|(p, f)| (p, Some(f))).unwrap_or((href, None));
    let joined = format!("{dir}{}", percent_decode(path));
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let mut out = parts.join("/");
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Encodes characters that aren't safe in an href (spaces and the like).
fn encode_href(href: &str) -> String {
    let mut out = String::with_capacity(href.len());
    for c in href.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '/' | '.' | '-' | '_' | '~' | '#' | ':' | '(' | ')' | '!' | '*' | '\'' | ',' | ';' | '=' | '&' | '+' | '@' | '$' => out.push(c),
            c => {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html",
        "xhtml" => "application/xhtml+xml",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "ncx" | "xml" | "opf" => "application/xml",
        "mp3" => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

// --- comics ---------------------------------------------------------------------

pub struct Comic {
    /// Page file names in reading order.
    pub names: Vec<String>,
    source: ComicSource,
}

enum ComicSource {
    Zip(PathBuf),
    /// Extracted in page order by a background thread; `done[i]` once page i is on disk.
    Rar { dir: PathBuf, done: Arc<(Mutex<Vec<bool>>, Condvar)> },
}

fn is_image(name: &str) -> bool {
    let lower = name.to_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    !lower.contains("__macosx") && !base.starts_with('.')
        && [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"].iter().any(|e| lower.ends_with(e))
}

/// "page 2" before "page 10".
fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut digits = String::new();
    let mut text = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !text.is_empty() {
                key.push((1, 0, std::mem::take(&mut text)));
            }
            digits.push(c);
        } else {
            if !digits.is_empty() {
                key.push((0, digits.parse().unwrap_or(u64::MAX), String::new()));
                digits.clear();
            }
            text.push(c);
        }
    }
    if !digits.is_empty() {
        key.push((0, digits.parse().unwrap_or(u64::MAX), String::new()));
    }
    if !text.is_empty() {
        key.push((1, 0, text));
    }
    key
}

impl Comic {
    pub fn open(book: &Book, cache: &Path) -> Result<Self, String> {
        match book.kind {
            Kind::Cbz => {
                let zip = zip::ZipArchive::new(File::open(&book.path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let mut names: Vec<String> = zip.file_names().filter(|n| is_image(n)).map(String::from).collect();
                names.sort_by_key(|n| natural_key(n));
                Ok(Self { names, source: ComicSource::Zip(book.path.clone()) })
            }
            Kind::Cbr => {
                let listing = unrar::Archive::new(&book.path).open_for_listing().map_err(|e| e.to_string())?;
                let mut names: Vec<String> = listing
                    .flatten()
                    .filter(|h| h.is_file())
                    .map(|h| h.filename.to_string_lossy().into_owned())
                    .filter(|n| is_image(n))
                    .collect();
                names.sort_by_key(|n| natural_key(n));
                let dir = cache.join(&book.id);
                fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let done = Arc::new((Mutex::new(vec![false; names.len()]), Condvar::new()));
                let (path, order, flags, out) = (book.path.clone(), names.clone(), done.clone(), dir.clone());
                // Solid RAR: one sequential pass, writing pages as they come out.
                std::thread::spawn(move || {
                    let index: HashMap<String, usize> = order.iter().enumerate().map(|(i, n)| (n.clone(), i)).collect();
                    let Ok(mut archive) = unrar::Archive::new(&path).open_for_processing() else { return };
                    loop {
                        let Ok(Some(header)) = archive.read_header() else { break };
                        let name = header.entry().filename.to_string_lossy().into_owned();
                        let next = match index.get(&name) {
                            Some(&i) => match header.read() {
                                Ok((data, rest)) => {
                                    let _ = fs::write(out.join(i.to_string()), data);
                                    let (lock, cv) = &*flags;
                                    if let Ok(mut d) = lock.lock() {
                                        d[i] = true;
                                    }
                                    cv.notify_all();
                                    rest
                                }
                                Err(_) => break,
                            },
                            None => match header.skip() {
                                Ok(rest) => rest,
                                Err(_) => break,
                            },
                        };
                        archive = next;
                    }
                    // Wake anyone waiting on a page that never came.
                    let (lock, cv) = &*flags;
                    if let Ok(mut d) = lock.lock() {
                        for v in d.iter_mut() {
                            *v = true;
                        }
                    }
                    cv.notify_all();
                });
                Ok(Self { names, source: ComicSource::Rar { dir, done } })
            }
            Kind::Epub => Err("not a comic".into()),
        }
    }

    /// Page `n` (0-based): its name and bytes.
    pub fn page(&self, n: usize) -> Option<(String, Vec<u8>)> {
        let name = self.names.get(n)?.clone();
        match &self.source {
            ComicSource::Zip(path) => {
                let mut zip = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
                let mut f = zip.by_name(&name).ok()?;
                let mut body = Vec::with_capacity(f.size() as usize);
                f.read_to_end(&mut body).ok()?;
                Some((name, body))
            }
            ComicSource::Rar { dir, done } => {
                let (lock, cv) = &**done;
                let mut d = lock.lock().ok()?;
                while !d[n] {
                    d = cv.wait_timeout(d, Duration::from_secs(30)).ok()?.0;
                }
                drop(d);
                fs::read(dir.join(n.to_string())).ok().map(|b| (name, b))
            }
        }
    }
}

/// A minimal comic viewer for the webview prototype: arrow keys or clicks turn
/// pages; the next pages are prefetched.
const COMIC_PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Comic</title>
<style>html,body{margin:0;height:100%;background:#110C09;color:#ECDCC0;font:14px system-ui}
#page{display:block;margin:auto;max-width:100%;max-height:100vh;object-fit:contain}
#bar{position:fixed;bottom:8px;left:0;right:0;text-align:center;opacity:.7}</style></head>
<body><img id="page" alt=""><div id="bar"></div><script>
const q=new URLSearchParams(location.search);const id=q.get('id');let n=0,total=0;
const img=document.getElementById('page'),bar=document.getElementById('bar');
const url=i=>`/comics/${id}/page/${i}`;let pre=[];
function show(i){n=Math.max(0,Math.min(total-1,i));const t=performance.now();
 img.onload=()=>{bar.textContent=`Page ${n+1} of ${total} · ${Math.round(performance.now()-t)} ms`;
  if(!window.__firstPage){window.__firstPage=performance.now();window.ipc?.postMessage?.('first-page');window.__TAURI_INTERNALS__?.invoke?.('first_page')}};
 img.src=url(n);pre=[];for(let k=1;k<=2;k++){if(n+k<total){const p=new Image();p.src=url(n+k);pre.push(p)}}}
fetch(`/comics/${id}/pages.json`).then(r=>r.json()).then(j=>{total=j.pages;show(0)});
addEventListener('keydown',e=>{if(e.key==='ArrowRight'||e.key===' ')show(n+1);if(e.key==='ArrowLeft')show(n-1)});
img.addEventListener('click',e=>show(e.offsetX>img.width/2?n+1:n-1));
</script></body></html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["p10.jpg", "p2.jpg", "p1.jpg"];
        v.sort_by_key(|n| natural_key(n));
        assert_eq!(v, ["p1.jpg", "p2.jpg", "p10.jpg"]);
    }

    #[test]
    fn hrefs() {
        assert_eq!(resolve("OEBPS/text/", "../img/a%20b.jpg"), "OEBPS/img/a b.jpg");
        assert_eq!(resolve("", "ch1.xhtml#s1"), "ch1.xhtml#s1");
        assert_eq!(encode_href("OEBPS/a b.jpg"), "OEBPS/a%20b.jpg");
        assert_eq!(percent_decode("a%20b"), "a b");
    }
}
