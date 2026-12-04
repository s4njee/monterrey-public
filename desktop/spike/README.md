# D0 spike: Tauri vs gpui

Throwaway prototypes behind [ADR 0005](../../docs/adr/0005-desktop-toolkit.md). The decision
was Tauri 2.

- `core/`: the shared EPUB→Readium manifest converter, comic reader and `monterrey://`
  server. `cargo run -p spike-core --example dump -- book.epub` prints a manifest.
- `tauri/`: the web reader (`web/dist`, so run `npm run build` in `web/` first) in the
  system webview.
- `gpui/`: native comics, plus EPUBs in `gpui-webview`. It is a **separate workspace**
  (its wry and WebKitGTK versions conflict with Tauri's) and pins Rust 1.100.1 in
  `gpui/rust-toolchain.toml`.

```bash
cargo build --release -p spike-tauri
./target/release/spike-tauri --bench --open ../../tools/sample-library/books/Books/george-eliot_middlemarch.epub
(cd gpui && cargo build --release)
./gpui/target/release/spike-gpui --bench --open path/to/comic.cbr
```

`--bench` prints JSON: the first page (milliseconds from start, memory of the whole process
tree), then 20 page turns. On Linux, gpui opens an X11 window, which runs through XWayland
under Wayland.
