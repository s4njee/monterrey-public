# Monterrey Desktop

A small EPUB, PDF, and comic (CBZ, CBR) reader for Linux, then macOS and Windows. It runs the web reader
(`web/`) in the system webview, with a Rust core that reads books from your disk. See
[plan.md](plan.md) for goals and milestones, and [ADR 0005](../docs/adr/0005-desktop-toolkit.md)
for why it's Tauri.

**Size budget: 20 MB** for the binary and every installer bundle (`make desktop-size`).
With D3 the binary is 9.9 MB and every Linux package is 5.4–6.1 MB (see "Linux packages").

## Layout

| Folder | What it is |
|---|---|
| `core/` | `monterrey-core`: the library (EPUB, PDF, CBZ, CBR), local state, the local API, and the server client and sync (`server.rs`, `remote.rs`, `discovery.rs`) |
| `app/` | `monterrey-desktop`: the Tauri shell (`monterrey://` protocol, dialogs, drag and drop, the keychain, the menu bar, windows and their state, single instance) |
| `tools/size-check.sh` | Fails if the binary or a bundle is over budget |
| `tools/perf-check.sh` | Measures start-up, page turns and memory against the D3 budgets |
| `tools/linux-packages.sh`, `tools/flatpak.sh` | Build the release `.deb`, `.rpm` and Flatpak in Docker |
| `packaging/` | The `.desktop` file, AppStream metadata, UnRAR's licence, the Arch `PKGBUILD` and the Flatpak manifest |
| `spike/` | The D0 prototypes (Tauri and gpui), kept for reference |

The desktop app shares the web reader and serves the library API over `monterrey://localhost`.
Local PDFs are indexed by the bundled PDF.js worker and opened through bounded reads from the
Rust core. The worker and its rendering assets ship with the app.

Desktop EPUB pages run with scripting disabled. They can load assets from the open book and the
bundled reader fonts, and links within the publication stay usable offline. The shell handles library
operations separately. [Linux publication smoke test](spike/pdf/README.md#publication-isolation-smoke-test)

Desktop-only endpoints are under `/api/local/`.

| Endpoint | Does |
|---|---|
| `POST /api/local/pick-files` | Native Open dialog; adds and returns `{ids, failed}` (app) |
| `POST /api/local/pick-folder` | Native folder dialog; adds the folder and scans it (app) |
| `GET /api/local` | Library folders and counts |
| `POST /api/local/files` `{paths}` | Adds files by path |
| `POST /api/local/folders` `{path}` | Adds a folder and scans it |
| `DELETE /api/local/folders?path=` | Removes a folder's books from the library (state is kept) |
| `POST /api/local/rescan` | Rescans every folder |
| `GET /api/local/server` | Server account, connection state, last sync, changes waiting |
| `GET /api/local/server/discover` | Servers found on the network (mDNS) |
| `POST /api/local/server/sign-in` `{address, name?, username, password}` | Signs in with the device flow; the token goes to the keychain |
| `POST /api/local/server/sign-out` | Revokes the token and forgets the server's books (downloads stay) |
| `POST /api/local/server/sync` | Syncs now |
| `POST /api/local/server/downloads` `{id}` | Downloads a server book and links it to the server's id |
| `DELETE /api/local/server/downloads/{id}` | Deletes a downloaded copy |

Data lives in the app data folder (`~/.local/share/dev.monterrey.desktop/` on Linux):
`library.json`, `state.json`, `covers/`, and for a server `server.json` (account without the
token, the server's book list, the sync queue) and `downloads/`. The token is in the system
keychain (Secret Service on Linux, so GNOME Keyring or KWallet). Extracted CBR pages and scaled comic pages are in the
cache folder (`~/.cache/dev.monterrey.desktop/`).

## Build and run

Needs Rust (stable), Node (for `web/`), and WebKitGTK 4.1 on Linux (`webkit2gtk-4.1` on Arch).

```bash
make desktop-run ARGS=path/to/book.epub
```

```bash
make desktop-test
```

The core tests include a checked-in [offline reader fixture set](core/tests/fixtures/README.md).
CI also requires the larger `make sample-library` corpus. To smoke-test a different directory with
a small selection of EPUBs and comics, set `MONTERREY_SAMPLE_LIBRARY` to that directory and run
`cargo test -p monterrey-core --test sample_library reads_the_sample_library` from `desktop/`.

```bash
make desktop-bundle
```

```bash
make desktop-size
```

`make desktop-run` builds `web/dist` first, because the app embeds it at compile time. With no
arguments it reopens the windows that were open at the last quit (or the library). Files and
folders on the command line are added and the first book opens; if the app is already running,
it opens them instead. Window sizes, the zoom level and the open windows are kept in
`windows.json` in the data folder.

Open PDFs with File → Open, drag and drop, or `monterrey path/to/document.pdf`. The first open
checks page sizes and metadata, and the app keeps your reading position in its local library.
Password-protected PDFs require an unlocked copy. [Packaged PDF smoke test](spike/pdf/README.md#local-reader-smoke-test)

Help ▸ Keyboard Shortcuts (Ctrl+/) lists the shortcuts. On KDE the app turns off the global-menu
GTK module for itself (it crashes muda's menu bar), so the menu bar is in the window.

### Windows preview

On Windows 11 x64, install stable Rust (MSVC), Node.js 26, and the Visual Studio C++ build tools
with the Windows SDK. Tauri's MSI build also needs the optional VBSCRIPT Windows feature.
From the repository root in PowerShell, run:

```powershell
.\desktop\tools\windows-package.ps1
```

The unsigned MSI is written to `desktop/target/x86_64-pc-windows-msvc/release/bundle/msi/`.
The [Desktop Windows preview workflow](../.github/workflows/desktop-windows.yml) runs the same
build and the Rust tests.
It runs on relevant pushes to `main` or by manual dispatch and uploads a Windows x64
artifact containing `monterrey.exe`, the MSI, and SHA-256 checksums.
It does not modify the macOS and Linux release workflow.

The MSI uses the installed Evergreen WebView2 runtime. If it is missing, the installer tries to
download the bootstrapper. On a disconnected PC without WebView2, install Microsoft's x64
[Evergreen Standalone Installer](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download)
before running the MSI. The reader itself does not need the internet for local books.

On a clean Windows 11 VM, install the MSI, disconnect the network, and copy the
[reader fixtures](core/tests/fixtures/) to a folder with spaces and non-ASCII characters in its name.
Open an EPUB, a PDF, a CBZ, and a CBR through Explorer's **Open with** picker, first with
Monterrey closed and then while it is running. Confirm the existing window receives the next
book and only one `monterrey.exe` process is running. Turn a page, close and reopen the app,
then check that it restores the book and the position. Also check drag and drop, a PDF scan,
and keyboard navigation with Narrator. An unsigned preview may prompt under SmartScreen.

### GitHub desktop releases

Run **Desktop release** from the repository’s Actions tab to build a universal macOS `.dmg`
and Linux x86_64 `.deb` and `.rpm` packages as downloadable workflow artifacts. Linux builds
inside the same Ubuntu 22.04 container used by `make desktop-packages`.

Once the workflow and release source are on GitHub, push a `desktop-v<version>` tag on the
release commit. The version must match both `desktop/Cargo.toml` and
`desktop/app/tauri.conf.json`. A successful tag run attaches all three installers and
`SHA256SUMS` to a draft GitHub Release. Reruns replace assets on the draft. Published releases
are left intact. [Desktop release workflow](../.github/workflows/desktop-release.yml)

```bash
git tag -a desktop-v0.1.0 -m "Monterrey Desktop 0.1.0"
git push origin desktop-v0.1.0
```

Without desktop signing secrets, the macOS artifact is ad-hoc signed for local testing.
For a Developer ID build, set the repository secrets `DESKTOP_APPLE_CERTIFICATE` (base64
encoded `.p12`), `DESKTOP_APPLE_CERTIFICATE_PASSWORD`, `DESKTOP_APPLE_SIGNING_IDENTITY`,
`DESKTOP_APPLE_ID`, `DESKTOP_APPLE_PASSWORD` (app-specific password), and
`DESKTOP_APPLE_TEAM_ID`. The job verifies the app’s notarization ticket before uploading.
[Tauri macOS signing and notarization](https://v2.tauri.app/distribute/sign/macos/)

### Generate the production backlog

Run the command below from the project root with `uv` installed and `ANTHROPIC_API_KEY` set.

```bash
uv run --script desktop/tools/generate-prod-backlog.py
```

For a file containing the raw key, add `--api-key-file ~/.config/anthropic`. The script uses
Claude Fable 5.2 to review the current desktop checkout and shared reader, then saves the result
to `desktop/backlog-prod.md`. `--max-budget-usd` sets the SDK's approximate stopping threshold
(default $8). Pass `--force` to replace an existing backlog after a successful run.

### Linux packages

| Package | Build | Output | Size |
|---|---|---|---|
| `.deb`, `.rpm` | `make desktop-packages` (Docker, Ubuntu 22.04) | `target/packages/` | 6.1 MB each |
| Arch (`monterrey-desktop-git`) | `cd packaging/arch && makepkg -si` | the package, installed | 6.0 MB |
| Flatpak (`dev.monterrey.Monterrey`, GNOME 51) | `make desktop-flatpak` (Docker) | `target/packages/monterrey.flatpak` | 5.4 MB |

- **`.deb` and `.rpm`.** These are built on Ubuntu 22.04 so they need only glibc 2.34. A binary
  built on CachyOS needs 2.39 and won't start on Debian 12. `make desktop-bundle` is the quick
  build for this machine only.
- **Tested.** Each package was installed in a clean container and opened a book under Xvfb:
  the `.deb` on Ubuntu 22.04, Ubuntu 24.04 and Debian 12, the `.rpm` on Fedora 42, and the Arch
  and Flatpak packages too. Each one registers as the default app for EPUB, CBZ and CBR files.
- **Arch.** The `PKGBUILD` builds the latest commit from GitHub. `MONTERREY_GIT=file://$PWD/../../..
  makepkg -si` builds this checkout's current branch instead. It can't go on the AUR while the
  repository is private and has no licence.
- **Flatpak.**
  - The build reads the last commit (git), not the working tree.
  - The GNOME runtime and SDK are downloaded once into `~/.cache/monterrey-tmp/flatpak`.
  - To install the bundle: `flatpak install --user target/packages/monterrey.flatpak`.
  - The sandbox can read and write your home folder, `/media`, `/run/media` and `/mnt`, where
    library folders live. It also gets the network (for the server) and the keyring.
  - Flathub would also need Cargo and npm sources listed in the manifest, and a domain to back
    the app ID.
- **Shared files.** All packages use the same files in `packaging/`: the `.desktop` file
  (`Exec=monterrey %F`, so double-clicking a book opens it), AppStream metadata, and UnRAR's
  licence. UnRAR's source is compiled in for CBR, and its licence allows that as long as the
  licence is shipped with it.
- **No AppImage.** It would have to bundle WebKitGTK (70+ MB).

### macOS package

On a Mac with Xcode, Rust installed through rustup, and Node, build the universal disk image with
`bash desktop/tools/macos-package.sh`. The script installs both macOS Rust targets, builds the
WKWebView frontend, and checks the executable and disk image against the 20 MB limits. The image
is under `desktop/target/universal-apple-darwin/release/bundle/dmg/`.

The bundle declares macOS 15.0 as its minimum and includes Apple Silicon and Intel slices. It
keeps a single frontend under `Contents/Resources/web`, with the compatibility build of PDF.js
and the offline fonts and PDF assets. Finder can hand EPUB, PDF, CBZ, and CBR files to the app.

The script defaults to ad-hoc signing for local testing. Distribution outside the Mac App Store
uses a Developer ID Application identity and Apple notarization. Set `APPLE_SIGNING_IDENTITY`
and configure the Tauri notarization credentials for a release. [Tauri macOS disk images](https://v2.tauri.app/distribute/dmg/) · [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

To test the packaged reader with fixture files, build with
`bash desktop/tools/macos-package.sh --features pdf-spike`, then run
`bash desktop/tools/macos-smoke.sh <disk-image> <fixture-directory>`. The fixture directory
contains `book.epub`, `guide.pdf`, `comic.cbz`, and `comic.cbr`. The smoke test launches the
bundled app through Launch Services and uses a scratch profile. Use the default build for the
disk image you distribute.

Verified on macOS 26.6.2 with a cold PDF launch, warm EPUB, CBZ, and CBR launches, a PDF
byte-range check in WKWebView, and PDF page restore under Rosetta. The production disk image
is 11.7 MB. The EPUB fixture rendered on a warm launch, but its last-opened timestamp did
not update during the check.

### Performance budgets

```bash
make desktop-perf
```

Builds a measuring release binary in `target/perf`, then reports start-up to the last-read page,
frames per second while turning pages, and memory at rest, failing if one is over budget
(`PERF_FIRST_PAGE_MS`, `PERF_MIN_FPS` and `PERF_MEMORY_MB` change the budgets).

### Checking the app by hand, scripted

Debug builds run the JavaScript file named by `MONTERREY_DEV_SCRIPT` in the page, and accept
`POST /api/local/dev-log` (printed to the terminal). Point `XDG_DATA_HOME` and `XDG_CACHE_HOME`
at a scratch folder to keep your own library out of it:

```bash
XDG_DATA_HOME=/tmp/m/data XDG_CACHE_HOME=/tmp/m/cache MONTERREY_DEV_SCRIPT=turn.js cargo run -p monterrey-desktop -- book.epub
```

### Checking sync against a server

`core/tests/server_sync.rs` signs in to a real server as this computer and as a second device,
and checks reading through the server, sync both ways, settings, downloads and sign-out. It's
skipped unless a server is given; run one locally on the sample library with a test admin
(`MONTERREY_ADMIN_USER`, `MONTERREY_ADMIN_PASSWORD`), then:

```bash
MONTERREY_TEST_SERVER=http://127.0.0.1:18080 MONTERREY_TEST_USER=… MONTERREY_TEST_PASSWORD=… cargo test -p monterrey-core --test server_sync
```
