# ADR 0001: Readium in Flutter via `flutter_readium`

- **Status:** Accepted for Android. The M2 app uses the pinned plugin for EPUB. **iOS and physical Android validation are open.**
- **Related:** plan.md §2, S0.3.1, S0.3.3, E2.5, E3.3; ADR 0002

## Context

The mobile reader must render EPUBs with Readium (pagination, preferences, custom
fonts, positions, portable Locators, selection/highlights) inside a Flutter app whose
chrome follows the Paper design. Options:

1. **`flutter_readium`** (notalib, pub.dev 0.10.1): a federated plugin wrapping Readium's
   kotlin-toolkit 3.4 and swift-toolkit (and ts-toolkit on web) behind one Dart API.
2. Fork it.
3. Write our own thin plugin around `EpubNavigatorFragment` / `EPUBNavigatorViewController`
   in a PlatformView.

## What the spike did

`spikes/readium_spike`: a Flutter 3.50 app depending on `flutter_readium: 0.10.1`. It opens
*Middlemarch* (Standard Ebooks) from an asset copied to a file, in `ReadiumReaderWidget`
with Paper preferences (`#F5EEE1`/`#3B2A1E`, Literata via `fontFamilyDeclarations`,
line height 1.65, justified, hyphens, publisher styles off), and a Flutter title bar and
footer around the native view. An automatic mode (`--dart-define=SPIKE_AUTO=true`) runs
the checks below and logs `SPIKE_ROW` JSON. Device: Android 36 emulator (Pixel Tablet, portrait).

## Results (Android)

| S0.3.1 criterion | Result |
|---|---|
| Builds with the documented setup (compileSdk 37, minSdk 24, desugaring, `FlutterFragmentActivity`; AGP 9.3 / Kotlin 2.4 / Gradle 9.5 from `flutter create`) | ✅ first build ~85 s |
| Open a local EPUB | ✅ debug: opened ~0.4 s, `ready` ~1.2–1.5 s · **release: opened 134 ms, `ready` 675 ms** |
| Next/previous page (swipe) | ✅ 10 swipes = 10 pages |
| Jump to a TOC entry (`goByLink`) | ✅ lands on `chapter-37.xhtml` (102 TOC entries) |
| `currentLocator` updates in Dart (`onTextLocatorChanged`) | ✅ |
| Restore a saved Locator (`goToLocator`) | ✅ (see portability below) |
| Preferences: theme colours, custom bundled font, paged ↔ scroll | ✅ (`out/android-*.png`) |
| Text selection reported to Dart | ✅ **with custom `selectionActions`** (Highlight / Note). The action event carries a Locator with `text.before/highlight/after`. Without custom actions, `onTextSelected` did not fire and only the system menu showed. |
| Flutter overlay above/below the PlatformView | ✅ renders correctly |
| 60 fps page turns | ✅ **on a hardware-accelerated emulator** (release build, host GPU, 40 swipe page turns, 3,710 frames): 1.19% janky, p50 5 ms, **p95 16 ms**, p99 32 ms, no slow UI-thread frames, no missed vsync. The software-GPU run (p50 21 ms) is discarded as unrepresentative. ⏳ Confirm on a real mid-range phone in M2. |

**Did not work:** `goToProgression(fraction)` stayed on the title page for EPUB. Use
`goToLocator` with a position-based Locator instead (the server can provide the positions list).

### Locator portability (S0.3.3)

Same EPUB file. Web = ts-toolkit at 1024×768; Android = kotlin-toolkit on a 1600×2560 tablet.

| Direction | Same chapter | Position delta |
|---|---|---|
| web → Android (5 Locators) | 5/5 | 0, 0, 0, **+1**, 0 |
| Android → web (5 Locators) | 5/5 | 0, **+1**, **+1**, 0, **+1** |

A position is about 1,024 characters, so cross-platform restores are accurate to within
about one page. In-resource `progression` differs by up to about 0.04 because each screen
paginates differently. Raw data: `docs/spikes/out/locators-*.json`.

## Decision

Use **`flutter_readium` as-is** behind our own `ReaderEngine` Dart interface (so a fork or
an own plugin stays possible), pinned to an exact version. Don't fork now: every
criterion that matters for M2 passed on Android, and the plugin also covers CBZ, search,
decorations and TTS for later milestones.

For CBZ the plan still prefers a Flutter-native viewer (streaming from the server's page
endpoint, spreads, webtoon mode). `flutter_readium`'s CBZ support is the fallback if that
proves expensive.

## Consequences and follow-ups

- **iOS is unverified.** The same spike must be run on a Mac with an iPad/iPhone simulator
  and a real device before M2 commits to iOS (swift-toolkit via SwiftPM, iOS 15+).
- **Sync UX** (S3.1.1): treat Locators as accurate to within about a page across platforms.
  Restore by `href` + `position`, keep `text` context for highlights, and prompt
  ("Continue from page N on Laptop?") rather than silently jumping when devices differ by
  more than a page.
- The "Highlight / Note" selection menu maps directly to `selectionActions`, and highlights
  are drawn with `applyDecorations` (to be verified in M3).
- The Android app uses `FlutterFragmentActivity`, compileSdk 37, minSdk 24 and core
  library desugaring. The M2 reader caches the server positions list to support offline
  scrubber seeks through `goToLocator`.
- Re-measure page turns on a real mid-range Android phone early in M2 (the emulator numbers
  above use a desktop GPU).
