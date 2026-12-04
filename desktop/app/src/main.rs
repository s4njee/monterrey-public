//! Monterrey Desktop: the web reader (`web/`, embedded at build time) in the
//! system webview, served with the local API over the `monterrey://` scheme.
//! No localhost port is opened.
//!
//!   monterrey [book.epub | document.pdf | comic.cbz | comic.cbr | folder]…
//!
//! Files given on the command line or dropped on a window are added to the
//! library and opened; folders become library folders. A second start hands its
//! files to the running app. Without files, the windows open at
//! the last quit come back (`windows.rs`), so it opens on the last-read page.
//!
//! A Monterrey server can be signed in to from the Server page (D2); its device
//! token is kept in the OS keychain (`keychain.rs`) and synced in the background.
//! The menu bar is in `menu.rs` (D3).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod keychain;
mod menu;
#[cfg(feature = "pdf-spike")]
mod pdf_spike;
#[cfg(feature = "perf")]
mod perf;
mod security;
#[cfg(unix)]
mod single;
mod windows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use monterrey_core::{Core, Request, Response, Store};
use serde_json::{Value, json};
use tauri::http;
use tauri::{AppHandle, DragDropEvent, Manager, RunEvent, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::windows::Windows;

/// Tells the web app it's running in the desktop shell (see web/src/platform.ts).
const INIT_SCRIPT: &str = "window.__MONTERREY_DESKTOP__ = { version: 1 };";

#[derive(Default)]
struct OpenEvents(Mutex<HashMap<String, Vec<Value>>>);

impl OpenEvents {
    fn push(&self, label: &str, event: Value) {
        if let Ok(mut pending) = self.0.lock() {
            pending.entry(label.to_string()).or_default().push(event);
        }
    }

    fn take(&self, label: &str) -> Vec<Value> {
        self.0.lock().ok().and_then(|mut pending| pending.remove(label)).unwrap_or_default()
    }
}

/// Finder and the Windows single-instance plugin can deliver files during startup.
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct StartupOpens(Mutex<Option<Vec<PathBuf>>>);

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl StartupOpens {
    fn new() -> Self {
        Self(Mutex::new(Some(Vec::new())))
    }

    fn read_pending(&self) -> Vec<PathBuf> {
        self.0.lock().ok().and_then(|mut pending| pending.as_mut().map(std::mem::take)).unwrap_or_default()
    }

    fn initialized(&self) -> Vec<PathBuf> {
        self.0.lock().ok().and_then(|mut pending| pending.take()).unwrap_or_default()
    }

    fn dispatch(&self, app: &AppHandle, paths: Vec<PathBuf>) {
        if let Ok(mut state) = self.0.lock()
            && let Some(pending) = state.as_mut()
        {
            pending.extend(paths);
            return;
        }
        let app = app.clone();
        std::thread::spawn(move || opened_elsewhere(&app, &paths));
    }
}

fn main() {
    keep_menu_in_window();
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // Already running: it opens the files (or comes forward) instead.
    #[cfg(unix)]
    if single::forward(&args) {
        return;
    }

    let builder = tauri::Builder::default();
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let builder = builder.manage(StartupOpens::new());
    // Register first so a second process exits before it touches the library.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        app.state::<StartupOpens>().dispatch(app, forwarded_paths(args, &cwd));
    }));
    let builder = builder
        .manage(OpenEvents::default())
        .plugin(tauri_plugin_dialog::init())
        .menu(menu::build)
        .on_menu_event(|app, event| menu::handle(app, event.id().as_ref()))
        .register_asynchronous_uri_scheme_protocol("monterrey", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let label = ctx.webview_label().to_string();
            // Book files and dialogs can take a while: never block the UI thread.
            std::thread::spawn(move || responder.respond(serve(&app, &label, &request)));
        });
    #[cfg(feature = "perf")]
    let builder = builder.manage(perf::Perf::default());
    builder
        .setup(move |app| {
            let data = app.path().app_data_dir()?;
            let cache = app.path().app_cache_dir()?;
            app.manage(Windows::load(&data));
            let core = Arc::new(Core::with_secrets(Store::open(data, cache), Box::new(keychain::Keychain::open())));
            app.manage(core.clone());
            #[cfg(feature = "pdf-spike")]
            if let Some(probe) = pdf_spike::Probe::from_env()? {
                app.manage(probe);
                windows::open(app.handle(), Some("main"), "/pdf-spike.html")?;
                return Ok(());
            }
            let handle = app.handle().clone();
            core.server.set_notify(Box::new(move || library_changed(&handle)));
            core.start_sync();

            #[cfg(unix)]
            {
                let handle = app.handle().clone();
                single::listen(move |message| opened_elsewhere(&handle, &message.paths));
            }

            #[cfg(any(target_os = "macos", target_os = "windows"))]
            let args: Vec<_> = args.into_iter().chain(app.state::<StartupOpens>().read_pending()).collect();
            let (ids, failed) = core.add_paths(&args);
            for (path, error) in &failed {
                eprintln!("monterrey: {}: {error}", path.display());
            }
            if !failed.is_empty() {
                app.state::<OpenEvents>().push("main", opened_json(&[], &failed));
            }
            let session = app.state::<Windows>().session();
            let pages = match ids.first() {
                Some(id) => vec![format!("/read/{id}")],
                None if args.is_empty() && !session.is_empty() => session,
                None => vec!["/".into()],
            };
            for (i, page) in pages.iter().enumerate() {
                windows::open(app.handle(), (i == 0).then_some("main"), page)?;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                let opens = app.state::<StartupOpens>();
                let late = opens.initialized();
                if !late.is_empty() {
                    opens.dispatch(app.handle(), late);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            if matches!(event, WindowEvent::Destroyed) {
                app.state::<OpenEvents>().take(window.label());
                return;
            }
            let Some(webview) = app.get_webview_window(window.label()) else { return };
            match event {
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    let (app, paths) = (app.clone(), paths.clone());
                    std::thread::spawn(move || {
                        let core = app.state::<Arc<Core>>();
                        let (ids, failed) = core.add_paths(&paths);
                        announce(&webview, &ids, &failed);
                    });
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => app.state::<Windows>().remember(&webview),
                WindowEvent::CloseRequested { .. } => {
                    let windows = app.state::<Windows>();
                    windows.remember(&webview);
                    // The last window: the app quits, so this is what to reopen.
                    if app.webview_windows().len() <= 1 {
                        windows.set_session(vec![windows::page_of(&webview)]);
                    }
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("Monterrey couldn't start")
        .run(|app, event| match event {
            RunEvent::Exit => flush(app),
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } => {
                let paths: Vec<_> = urls.into_iter().filter_map(|url| url.to_file_path().ok()).collect();
                if !paths.is_empty() {
                    app.state::<StartupOpens>().dispatch(app, paths);
                }
            }
            _ => {}
        });
}

#[cfg(target_os = "windows")]
fn forwarded_paths(args: Vec<String>, cwd: &str) -> Vec<PathBuf> {
    // Explorer generally sends absolute paths. Resolve relative CLI paths
    // against the second process's working directory, not our own.
    args.into_iter().skip(1).map(|arg| std::path::Path::new(cwd).join(arg)).collect()
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn explorer_and_cli_forward_paths_to_the_running_instance() {
    let args = [
        r"C:\Program Files\Monterrey\monterrey.exe",
        r"Manga 空.cbz",
        r"D:\PDF\Two pages.pdf",
        r"\\books\share\Read.epub",
    ];
    let books = forwarded_paths(args.map(String::from).to_vec(), r"C:\My Books");
    assert_eq!(
        books,
        [r"C:\My Books\Manga 空.cbz", r"D:\PDF\Two pages.pdf", r"\\books\share\Read.epub"].map(PathBuf::from)
    );
    assert!(forwarded_paths(vec![args[0].into()], r"C:\My Books").is_empty());
}

/// KDE's global menu (`appmenu-gtk-module`, loaded through `GTK_MODULES`)
/// recurses without end when muda attaches a menu bar, and the app dies of a
/// stack overflow. Without the module the menu bar stays in the window.
/// Runs first in `main`, before GTK and any other thread start.
fn keep_menu_in_window() {
    if cfg!(target_os = "linux")
        && let Ok(modules) = std::env::var("GTK_MODULES")
        && modules.contains("appmenu-gtk-module")
    {
        let kept: Vec<&str> = modules.split(':').filter(|m| !m.is_empty() && *m != "appmenu-gtk-module").collect();
        // SAFETY: single-threaded here; nothing else reads the environment yet.
        unsafe {
            std::env::set_var("GTK_MODULES", kept.join(":"));
            std::env::remove_var("UBUNTU_MENUPROXY");
        }
    }
}

/// Files from a second start (`monterrey book.epub` while running).
fn opened_elsewhere(app: &AppHandle, paths: &[PathBuf]) {
    let core = app.state::<Arc<Core>>().inner().clone();
    let (ids, failed) = core.add_paths(paths);
    let window = windows::focused(app);
    if let Some(w) = &window {
        announce(w, &ids, &failed);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    } else {
        if !failed.is_empty() {
            app.state::<OpenEvents>().push("main", opened_json(&[], &failed));
        }
        let page = ids.first().map_or_else(|| "/".to_string(), |id| format!("/read/{id}"));
        let _ = windows::open(app, Some("main"), &page);
    }
}

/// Sends the last reading position before quitting, waiting at most two seconds.
fn flush(app: &AppHandle) {
    let core = app.state::<Arc<Core>>().inner().clone();
    if core.server.client().is_none() {
        return;
    }
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = core.sync_now(true);
        let _ = done.send(());
    });
    let _ = wait.recv_timeout(Duration::from_secs(2));
}

/// The page's start-up script. Debug and PDF probe builds also run `$MONTERREY_DEV_SCRIPT`
/// (a JavaScript file), which the desktop checks use to drive the reader.
pub(crate) fn init_script() -> String {
    let mut script = INIT_SCRIPT.to_string();
    if cfg!(any(debug_assertions, feature = "pdf-spike"))
        && let Some(extra) = std::env::var_os("MONTERREY_DEV_SCRIPT").and_then(|p| std::fs::read_to_string(p).ok())
    {
        script.push_str("\nif (window.top === window) {\n");
        script.push_str(&extra);
        script.push_str("\n}");
    }
    #[cfg(feature = "perf")]
    if let Some(extra) = perf::script() {
        script.push_str("\nif (window.top === window) {\n");
        script.push_str(&extra);
        script.push_str("\n}");
    }
    script
}

/// Tells a page what was just added (it opens the first book or shows the problems).
pub(crate) fn announce(window: &WebviewWindow, ids: &[String], failed: &[(PathBuf, String)]) {
    // Finder can deliver files before the first page has attached its listener.
    window.state::<OpenEvents>().push(window.label(), opened_json(ids, failed));
    let _ = window.eval("window.dispatchEvent(new Event('monterrey:opened'))");
}

fn opened_json(ids: &[String], failed: &[(PathBuf, String)]) -> Value {
    let failed: Vec<Value> = failed
        .iter()
        .map(|(p, e)| json!({"path": p, "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "error": e}))
        .collect();
    json!({"ids": ids, "failed": failed})
}

fn library_changed(app: &AppHandle) {
    for window in app.webview_windows().values() {
        let _ = window.eval("window.dispatchEvent(new Event('monterrey:library-changed'))");
    }
}

fn serve(app: &AppHandle, label: &str, request: &http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    #[cfg(feature = "pdf-spike")]
    if let Some(probe) = app.try_state::<pdf_spike::Probe>()
        && let Some(response) = probe.serve(app, request)
    {
        return response;
    }
    let uri = request.uri();
    let path = uri.path();
    let method = request.method().as_str();
    let response = if path.starts_with("/api/") {
        let core = app.state::<Arc<Core>>();
        match (method, path) {
            ("POST", "/api/local/open-events") => Response::json(&json!(app.state::<OpenEvents>().take(label))),
            ("POST", "/api/local/pick-files") => {
                let (ids, failed) = core.add_paths(&pick_paths(app));
                Response::json(&opened_json(&ids, &failed))
            }
            ("POST", "/api/local/pick-folder") => pick_folder(app, &core),
            // Ctrl/middle click on a book: a window of its own.
            ("POST", "/api/local/windows") => {
                let body: Value = serde_json::from_slice(request.body()).unwrap_or(Value::Null);
                match windows::open(app, None, body["page"].as_str().unwrap_or("/")) {
                    Ok(_) => Response::no_content(),
                    Err(e) => Response::error(500, &e.to_string()),
                }
            }
            // Lets MONTERREY_DEV_SCRIPT report back to the terminal in test builds.
            ("POST", "/api/local/dev-log") if cfg!(any(debug_assertions, feature = "pdf-spike")) => {
                eprintln!("[page] {}", String::from_utf8_lossy(request.body()));
                Response::no_content()
            }
            // Debug builds: runs a menu item (the desktop checks can't click the menu bar).
            ("POST", "/api/local/dev-menu") if cfg!(debug_assertions) => {
                menu::handle(app, uri.query().unwrap_or(""));
                std::thread::sleep(Duration::from_millis(600));
                let open: Vec<Value> = app
                    .webview_windows()
                    .iter()
                    .map(|(label, w)| json!({"label": label, "page": windows::page_of(w)}))
                    .collect();
                Response::json(&json!({"windows": open}))
            }
            #[cfg(feature = "perf")]
            ("POST", p) if p.starts_with("/api/local/perf/") => perf::handle(app, p, request.body()),
            _ => {
                let range = request.headers().get(http::header::RANGE).and_then(|value| value.to_str().ok());
                let response = core.handle_with_range(
                    &Request { method, path, query: uri.query().unwrap_or(""), body: request.body() },
                    range,
                );
                if method == "POST" && path == "/api/local/pdf/complete" && response.status == 204 {
                    library_changed(app);
                }
                response
            }
        }
    } else {
        assets::serve(app, path)
    };
    let mut builder = http::Response::builder()
        .status(response.status)
        .header("Content-Type", &response.mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Cache-Control", response.cache.unwrap_or("no-cache"));
    for (name, value) in response.headers {
        builder = builder.header(name, value);
    }
    if let Some(policy) = security::policy(path, &response.mime) {
        builder = builder.header("Content-Security-Policy", policy);
        builder = builder.header("X-Frame-Options", "DENY");
    }
    builder.body(response.body).unwrap_or_else(|_| http::Response::new(Vec::new()))
}

/// The system's Open dialog. Blocks: call it off the UI thread.
pub(crate) fn pick_paths(app: &AppHandle) -> Vec<PathBuf> {
    let picked = app
        .dialog()
        .file()
        .set_title("Open books")
        .add_filter("Books, PDFs and comics", &["epub", "pdf", "cbz", "cbr"])
        .blocking_pick_files();
    picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect()
}

/// The system's folder dialog; adds and scans the folder. Blocks.
pub(crate) fn pick_folder(app: &AppHandle, core: &Core) -> Response {
    let Some(folder) = app.dialog().file().set_title("Add a folder to your library").blocking_pick_folder() else {
        return Response::json(&json!({"cancelled": true}));
    };
    let Ok(path) = folder.into_path() else { return Response::error(400, "that folder can't be used") };
    core.add_folder(json!({"path": path}))
}
