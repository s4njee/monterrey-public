//! D0 spike, option A (desktop/plan.md): Tauri 2 with the system webview showing
//! the real web reader. Everything (the web build and the books) is served by
//! spike-core over the `monterrey://` scheme, so no localhost port is opened.
//!
//!   spike-tauri [--bench] [--open <file>] <files or folders…>
//!
//! With `--open <epub>` the web reader opens that book; with a .cbz/.cbr the
//! minimal comic viewer opens it. `--bench` prints timing and memory as JSON
//! once the first page has rendered (and after a few page turns), then exits.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spike_core::bench::{BENCH_SCRIPT, tree_rss_mb};
use spike_core::{Kind, Library};
use tauri::http;
use tauri::{WebviewUrl, WebviewWindowBuilder};



fn main() {
    let start = Instant::now();
    let mut args = std::env::args().skip(1).peekable();
    let (mut bench, mut open, mut paths) = (false, None, Vec::new());
    while let Some(a) = args.next() {
        match a.as_str() {
            "--bench" => bench = true,
            "--open" => open = args.next().map(PathBuf::from),
            _ => paths.push(PathBuf::from(a)),
        }
    }
    if let Some(o) = &open {
        paths.push(o.clone());
    }
    let web_dist = std::env::var_os("MONTERREY_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../web/dist")));
    let cache = std::env::temp_dir().join("monterrey-spike-cache");
    let library = Arc::new(Library::scan(&paths, Some(web_dist), cache));

    let page = match open.as_ref().and_then(|o| library.books.iter().find(|b| &b.path == o)) {
        Some(b) if b.kind == Kind::Epub => format!("monterrey://localhost/spike/reader?id={}", b.id),
        Some(b) => format!("monterrey://localhost/comic.html?id={}", b.id),
        None => "monterrey://localhost/spike/reader".to_string(),
    };

    let first: Arc<Mutex<Option<Duration>>> = Arc::default();
    let lib = library.clone();
    let first_page = first.clone();
    tauri::Builder::default()
        .register_uri_scheme_protocol("monterrey", move |_ctx, request| {
            let uri = request.uri();
            let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
            if let Some(what) = path.strip_prefix("/__bench/") {
                bench_report(what, start, &first_page, bench);
                return http::Response::builder().status(204).body(Vec::new()).unwrap();
            }
            let r = lib.serve(path);
            http::Response::builder()
                .status(r.status)
                .header("Content-Type", r.mime)
                .header("Access-Control-Allow-Origin", "*")
                .body(r.body)
                .unwrap()
        })
        .setup(move |app| {
            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::CustomProtocol(page.parse().unwrap()))
                .title("Monterrey — Tauri spike")
                .inner_size(1280.0, 900.0);
            if bench {
                window = window.initialization_script(BENCH_SCRIPT);
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("tauri app failed");
}

/// Prints a JSON line per measurement; exits after the page turns when benchmarking.
fn bench_report(what: &str, start: Instant, first: &Mutex<Option<Duration>>, bench: bool) {
    if !bench {
        return;
    }
    let (kind, query) = what.split_once('?').unwrap_or((what, ""));
    match kind {
        "first-page" => {
            let elapsed = start.elapsed();
            *first.lock().unwrap() = Some(elapsed);
            println!("{{\"first_page_ms\": {}, \"rss_mb\": {:.1}}}", elapsed.as_millis(), tree_rss_mb());
        }
        "turns" => {
            let times: Vec<f64> = query.trim_start_matches("ms=").split(',').filter_map(|t| t.parse().ok()).collect();
            let mut sorted = times.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let p95 = sorted.get(((sorted.len() as f64) * 0.95) as usize).or(sorted.last()).copied().unwrap_or(0.0);
            println!(
                "{{\"turns_ms\": {:?}, \"turn_median_ms\": {:.1}, \"turn_p95_ms\": {:.1}, \"rss_after_turns_mb\": {:.1}}}",
                times,
                sorted.get(sorted.len() / 2).copied().unwrap_or(0.0),
                p95,
                tree_rss_mb()
            );
            std::process::exit(0);
        }
        _ => {}
    }
}
