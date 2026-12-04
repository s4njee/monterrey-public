# ADR 0005: Desktop toolkit — Tauri 2 with the system webview

- **Status:** Accepted, from the D0 spike on Linux. **macOS and Windows numbers are still open.**
- **Related:** desktop/plan.md §2, §3 and D0 (SD0.1–SD0.3); ADR 0002 (web reader), ADR 0003 (server core)

## Context

The desktop reader must be a small Rust binary that reads EPUB, CBZ and CBR files from disk
and from a Monterrey server, in the Paper/coffee design. desktop/plan.md §2 argues that EPUB
needs a real web engine for fidelity and for Readium Locators that match the web and iPad
readers. On that basis it recommends Tauri 2 over gpui, and leaves the choice to be confirmed
by measurement.

Options measured:

1. **Tauri 2**: the system webview (WebKitGTK on Linux) showing the existing `web/` reader.
2. **gpui + webview**: Zed's GPUI (`gpui-kit` 0.12 → `gpui-pre` 0.3.15) drawing comics
   natively, with EPUBs in `gpui-webview` 0.12 (wry inside a gpui window).

A third option, gpui with its own EPUB renderer, was not prototyped. Section 2.1 of the plan
rules it out on fidelity.

## What the spike did

`desktop/spike/` contains three crates:

- **`core`** (shared): opens EPUBs and comics, and serves everything over a `monterrey://`
  custom protocol, with no localhost port.
  - EPUB: OPF and nav/NCX become a Readium Web Publication Manifest with `positions.json`.
  - Comics: CBZ via `zip`; CBR via `unrar`, extracted in page order on a background thread.
- **`tauri`**: one webview window. It shows the real web reader (`web/dist`, embedded in the
  binary) for EPUBs, and a minimal HTML viewer for comics.
- **`gpui`**: one gpui window, built as its own workspace (see below).
  - EPUBs: the same web reader in a `gpui-webview`.
  - Comics: decoded with the `image` crate on a background thread, holding the previous page,
    the current one and the next two, and drawn as gpui images.

`--bench` prints the same JSON from both:
- time from process start to the first page drawn;
- 20 page turns (for EPUBs, after 8 warm-up turns past the front matter);
- resident memory of the process and all its children (the WebKit web and network processes).

The measurement code is shared in `core/src/bench.rs`.

### The core matches the server

On all 19 EPUBs in the library, the core's manifest matches the Go server's (go-toolkit) on
reading order, total positions and top-level contents. Getting there needed four rules, all
easy to get wrong:

1. **Positions come from the compressed size.** go-toolkit gives each reading-order item
   `ceil(compressed zip entry size / 1024)` positions, with a minimum of one. It does not use
   the uncompressed size or the text length.
2. **`linear="no"` spine items** stay out of the reading order, so they don't count towards
   positions.
3. **Contents fallback:** use the EPUB 3 nav document. Without one, use the NCX named by the
   spine's `toc` attribute, then any manifest item whose media type is NCX.
4. **XML entities in titles:** quick-xml reports `&amp;` and other entities as separate
   events. Joining them avoids titles cut short, such as "Don Quixote (Barnes".

## Results (Linux: CachyOS, KDE Plasma on Wayland, release builds)

Each cell shows the result of two runs. The first number is a cold or first run, the second a warm one.

| | Tauri 2 | gpui + gpui-webview |
|---|---|---|
| Binary size (stripped, LTO, `opt-level="s"`) | **6.8 MB**, including the 4.4 MB `web/dist` | 17.5 MB, *excluding* `web/dist` |
| System libraries | WebKitGTK 4.1 | WebKitGTK 4.1, plus Vulkan and X11 |
| Display server | Native Wayland | **X11 or XWayland only** (`gpui-webview` can't embed in a Wayland window) |
| Toolchain | Stable 1.98 | **Rust ≥ 1.100** (`gpui-pre` uses `std::mem::DropGuard`) |
| **Middlemarch EPUB**: first page | 965–1180 ms / 601 ms | 1112–1335 ms |
| EPUB: page turn, median / p95 (to the turn animation settling) | **57 / 89 ms** | 67–69 / 133–138 ms |
| EPUB: memory after 20 turns | **310–339 MB** | 329–348 MB |
| **Akira 01.cbr** (6 MB): first page | 589 / 255 ms | **224 ms** |
| Akira: memory at first page, then after 20 turns | 269–284 → 343–356 MB | **91 → 170 MB** |
| **Marvel's Greatest Superhero Battles.cbr** (209 MB): first page | 767–806 ms | 1064 / **377 ms** |
| 209 MB CBR: memory at first page, then after 20 turns | 272–293 → 281–323 MB | **102–109 → 315–342 MB** |
| Comic page turn | 0–1 ms (prefetched `<img>` ready; **paint not included**) | **10.5–11.3 ms median, 12–19 ms p95** (until the frame is drawn) |
| International Iron Man.cbz (AVIF pages) | Shows (WebKit decodes AVIF); 574–920 MB after 20 turns | **Doesn't show**: gpui and the `image` crate here have no AVIF |
| EPUB rendering | The web reader | Identical (the same WebKitGTK and the same web reader) |

The screenshots match. The gpui comic window draws the page centred on Night `#110C09`. The
gpui EPUB window shows the same reader as the Tauri prototype and Chrome.

### Other findings

- **Two lockfiles.** `gpui-webview` needs wry 0.57; Tauri 2.x is on wry 0.55. Both link the
  native WebKitGTK and GTK bindings, and Cargo allows one version of a native library per
  lockfile. In one workspace, Cargo quietly downgraded Tauri to 2.11.6, which doesn't compile,
  so the gpui crate is a separate workspace. Shipping gpui and Tauri pieces in one binary is
  therefore not possible today.
- **The webview covers gpui.** Without the `gpui-fast` backend, gpui can't draw over the
  embedded webview. Popovers and sheets over an EPUB page would have to sit beside it.
- **Comic memory comes from full-size decoding in both prototypes.** A 3,000 px page is about
  36 MB as BGRA. Both need Rust-side downscaling to the window size, as plan §3 already says.
  gpui at rest is far leaner (about 100 MB against about 280 MB), because there's no web
  process.
- **gpui's comic turns are fast and steady:** about 11 ms to a drawn frame, with no jank. The
  Tauri number isn't comparable, because it stops before paint. Neither is a problem at
  human speed.

## Decision

**Tauri 2 with the system webview, reusing `web/`.** This confirms desktop/plan.md §2.4.

The gpui prototype is not better on size: it's 2.6× larger before it even carries the web
reader. Its EPUB is the same WebKitGTK, so fidelity is equal, not better. It also arrives with
an X11-only restriction, a newer toolchain, an experimental bridge and a lockfile conflict
with Tauri. SD0.3 required gpui to be clearly better on size **and** within reach on EPUB, and
it is neither.

gpui's real advantage is native comics: about 100 MB at rest and steady 11 ms turns. It is
worth carrying into the Tauri design as follows:

- **Comics in Tauri get Rust-side work:** decode, downscale to the window's pixel size and
  re-encode (or hand over raw frames). The webview should only ever receive screen-sized
  pages. This is ED1.3's main memory task, and the target is gpui's memory at rest.
- **AVIF stays a webview strength.** Downscaling in Rust must either decode AVIF too (dav1d)
  or pass AVIF pages through untouched.

**Revisit** if `gpui-webview` supports Wayland and shares a wry version with Tauri, *and*
there's a paged pure-Rust EPUB renderer with selection (for example, Blitz). Then the size and
dependency picture changes.

## Not measured yet

These are still open in SD0.2:

- **Platforms:** macOS and Windows. Also Tauri on X11, and package sizes (.deb, AppImage)
  rather than binaries.
- **Zoom and pan on a 4K comic page:** neither prototype has zoom.
- **Fidelity reference set** (backlog R9.1): only Middlemarch was compared. The Computer
  Graphics book, Arabic RTL, vertical Japanese and fixed layout are still to do. Both options
  use the same engine, so this no longer separates them, but it still matters for D1.
- **Locator round trip:** opening a position saved by the iPad.
