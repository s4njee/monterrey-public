//! D0 spike, option B (desktop/plan.md): gpui. Comics are decoded in Rust and
//! drawn natively; EPUBs show the same web reader as the Tauri prototype, in a
//! wry webview embedded in the gpui window (gpui-webview).
//!
//!   spike-gpui [--bench] --open <file>
//!
//! On Linux the window runs on X11 (XWayland under Wayland): gpui-webview can't
//! embed a webview in a Wayland window. `--bench` prints the same JSON as
//! spike-tauri: first page, then 20 page turns.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, ObjectFit, RenderImage, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, img, px, rgb, size,
};
use gpui_kit as gpui;
use spike_core::bench::{self, BENCH_SCRIPT};
use spike_core::{Comic, Kind, Library};

const BACKGROUND: u32 = 0x110C09;

fn main() {
    let start = Instant::now();
    let mut args = std::env::args().skip(1);
    let (mut bench, mut open) = (false, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--bench" => bench = true,
            "--open" => open = args.next().map(PathBuf::from),
            _ => open = Some(PathBuf::from(a)),
        }
    }
    let Some(open) = open else {
        eprintln!("usage: spike-gpui [--bench] --open <file.epub|.cbz|.cbr>");
        std::process::exit(2);
    };
    let web_dist = std::env::var_os("MONTERREY_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../web/dist")));
    let cache = std::env::temp_dir().join("monterrey-spike-cache");
    let library = Arc::new(Library::scan(std::slice::from_ref(&open), Some(web_dist), cache));
    let Some(book) = library.books.iter().find(|b| b.path == open).cloned() else {
        eprintln!("not a book: {}", open.display());
        std::process::exit(1);
    };

    #[cfg(target_os = "linux")]
    let app = gpui::platform::linux(gpui::WindowingModes::X11);
    #[cfg(not(target_os = "linux"))]
    let app = gpui::platform::application();

    app.run(move |cx: &mut App| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(900.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Monterrey — gpui spike".into()), ..Default::default() }),
            ..Default::default()
        };
        if book.kind == Kind::Epub {
            let url = format!("monterrey://localhost/spike/reader?id={}", book.id);
            cx.open_window(options, |window, cx| cx.new(|cx| EpubView::new(library, url, bench, start, window, cx)))
                .expect("window");
        } else {
            let comic = library.comic(&book.id).expect("unreadable comic");
            cx.open_window(options, |window, cx| cx.new(|cx| ComicView::new(comic, bench, start, window, cx)))
                .expect("window");
        }
        cx.activate(true);
    });
}

// --- EPUB: the web reader in an embedded webview -------------------------------

struct EpubView {
    webview: Entity<gpui_webview::WebView>,
}

impl EpubView {
    fn new(library: Arc<Library>, url: String, bench: bool, start: Instant, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut builder = wry::WebViewBuilder::new()
            .with_custom_protocol("monterrey".into(), move |_id, request| {
                let path = request.uri().path_and_query().map(|p| p.as_str()).unwrap_or("/");
                if let Some(what) = path.strip_prefix("/__bench/") {
                    if bench {
                        bench::report(what, start);
                    }
                    return wry::http::Response::builder().status(204).body(Cow::Borrowed(&[][..])).unwrap();
                }
                let r = library.serve(path);
                wry::http::Response::builder()
                    .status(r.status)
                    .header("Content-Type", r.mime)
                    .header("Access-Control-Allow-Origin", "*")
                    .body(Cow::Owned(r.body))
                    .unwrap()
            })
            .with_background_color((0x11, 0x0C, 0x09, 0xFF))
            .with_url(url);
        if bench {
            builder = builder.with_initialization_script(BENCH_SCRIPT);
        }
        let webview = gpui_webview::WebView::build(builder, window, cx)
            .expect("couldn't embed the webview (on Linux it needs X11 or XWayland)");
        Self { webview: cx.new(|_| webview) }
    }
}

impl Render for EpubView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(BACKGROUND)).child(self.webview.clone())
    }
}

// --- Comics: decoded in Rust, drawn by gpui ------------------------------------

struct ComicView {
    comic: Arc<Comic>,
    page: usize,
    /// Decoded pages near the current one (BGRA, as gpui wants them).
    images: HashMap<usize, Arc<RenderImage>>,
    loading: HashSet<usize>,
    focus: FocusHandle,
    bench: Bench,
}

#[derive(Default)]
struct Bench {
    on: bool,
    start: Option<Instant>,
    first_reported: bool,
    awaiting_frame: bool,
    /// Set by the bench loop before a turn; cleared once the new page has been drawn.
    turn_started: Option<Instant>,
    times: Vec<f64>,
}

impl ComicView {
    fn new(comic: Arc<Comic>, bench: bool, start: Instant, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut this = Self {
            comic,
            page: 0,
            images: HashMap::new(),
            loading: HashSet::new(),
            focus,
            bench: Bench { on: bench, start: Some(start), ..Default::default() },
        };
        this.load_around(window, cx);
        if bench {
            cx.spawn_in(window, async move |this, cx| {
                let executor = cx.background_executor().clone();
                let timer = |ms| executor.timer(Duration::from_millis(ms));
                while !this.read_with(cx, |v, _| v.bench.first_reported).unwrap_or(true) {
                    timer(10).await;
                }
                timer(800).await;
                for _ in 0..20 {
                    let _ = this.update_in(cx, |v, window, cx| {
                        v.bench.turn_started = Some(Instant::now());
                        v.turn(1, window, cx);
                    });
                    let t = Instant::now();
                    while this.read_with(cx, |v, _| v.bench.turn_started.is_some()).unwrap_or(false)
                        && t.elapsed() < Duration::from_secs(3)
                    {
                        timer(2).await;
                    }
                    timer(120).await;
                }
                let times = this.read_with(cx, |v, _| v.bench.times.clone()).unwrap_or_default();
                bench::turns(&times);
            })
            .detach();
        }
        this
    }

    fn turn(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.comic.names.len().saturating_sub(1);
        let page = self.page.saturating_add_signed(delta).min(last);
        if page != self.page {
            self.page = page;
            self.load_around(window, cx);
            cx.notify();
        }
    }

    /// Keeps the previous page, this one and the next two decoded; frees the rest.
    fn load_around(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.comic.names.len();
        let keep = self.page.saturating_sub(1)..=(self.page + 2).min(count.saturating_sub(1));
        let stale: Vec<usize> = self.images.keys().filter(|k| !keep.contains(k)).copied().collect();
        for k in stale {
            if let Some(image) = self.images.remove(&k) {
                let _ = window.drop_image(image);
            }
        }
        // Current page first, then ahead, then behind.
        let wanted = [Some(self.page), Some(self.page + 1), Some(self.page + 2), self.page.checked_sub(1)];
        for n in wanted.into_iter().flatten().filter(|n| *n < count) {
            if self.images.contains_key(&n) || !self.loading.insert(n) {
                continue;
            }
            let comic = self.comic.clone();
            let decoded = cx.background_executor().spawn(async move { decode(&comic, n) });
            cx.spawn(async move |this, cx| {
                let image = decoded.await;
                let _ = this.update(cx, |v, cx| {
                    v.loading.remove(&n);
                    if let Some(image) = image {
                        v.images.insert(n, image);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Called once the frame showing the current page has been drawn.
    fn page_drawn(&mut self) {
        let b = &mut self.bench;
        b.awaiting_frame = false;
        if !b.first_reported {
            b.first_reported = true;
            bench::first_page(b.start.unwrap());
        } else if let Some(t) = b.turn_started.take() {
            b.times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
}

/// Decodes page `n` into a BGRA frame for gpui.
fn decode(comic: &Comic, n: usize) -> Option<Arc<RenderImage>> {
    let (_, bytes) = comic.page(n)?;
    let mut pixels = image::load_from_memory(&bytes).ok()?.into_rgba8();
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Render for ComicView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.images.get(&self.page).cloned();
        let b = &mut self.bench;
        if b.on && current.is_some() && !b.awaiting_frame && (!b.first_reported || b.turn_started.is_some()) {
            b.awaiting_frame = true;
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |v, _| v.page_drawn());
            });
        }
        div()
            .size_full()
            .bg(rgb(BACKGROUND))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| match e.keystroke.key.as_str() {
                "right" | "space" | "pagedown" | "down" => this.turn(1, window, cx),
                "left" | "pageup" | "up" => this.turn(-1, window, cx),
                _ => {}
            }))
            .flex()
            .items_center()
            .justify_center()
            .children(current.map(|image| img(image).size_full().object_fit(ObjectFit::Contain)))
    }
}
