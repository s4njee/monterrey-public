# ADR 0002 — Web reader: Go server streams RWPM, browser renders with Readium ts-toolkit

- **Status:** Accepted (spike S0.3.2, 2026-11-23)
- **Deciders:** project owner
- **Related:** plan.md §2, S1.4.4, M4; ADR 0001

## Context

The laptop/web reader needs to render EPUBs with the same pagination model, reading
preferences and **Locators** as the mobile apps, so that progress and highlights sync.
Options considered:

1. **Server: Readium go-toolkit → Readium Web Publication Manifest (RWPM); browser:
   Readium ts-toolkit `EpubNavigator`.**
2. Fork Thorium Web (React on ts-toolkit) and point it at our server.
3. Flutter web with `flutter_readium`'s web backend (which itself wraps ts-toolkit).
4. epub.js / foliate-js (non-Readium).

## What the spike did

- `server/internal/rwpm` opens EPUBs with go-toolkit v0.16.2 (`streamer.New(...).Open`),
  serves `manifest.json` (`Manifest.ToMap(selfLink)`), every linked resource
  (`Publication.Get`) and the positions service (`~readium/positions.json`).
  Mounted at `/spike/pubs/` when `MONTERREY_SPIKE_LIBRARY` is set.
- `web/src/spike/SpikeReader.tsx` loads that manifest into `@readium/navigator` 2.16.1
  with Paper preferences (Literata injected into content frames, `lineHeight 1.65`,
  justified, hyphens), Paper/Sepia/Dusk/Night page themes, tap-thirds and arrow keys.
- `web/e2e/spike-reader.mjs` drives it in headless Chrome: jumps to 5 points of
  *Middlemarch*, saves the Locator, reopens the reader from it, and compares.

## Results

| Check | Result |
|---|---|
| 14 EPUBs in the sample library (EPUB 2 NCX-only, EPUB 3, RTL Arabic, no-cover) | All open; corrupt file reports an error instead of crashing |
| Positions (Middlemarch) | 856, same list served to the browser |
| Restore from saved Locator, 5 points | **5/5 exact** (same href, position delta 0) |
| First render after navigation | ~150 ms on localhost |
| Paper/Night themes, Literata injection | Work via `submitPreferences` and injectables (`docs/spikes/out/web-*.png`) |
| Server binary | 62 MB default → **16 MB** with build tag `readium_nocloud` (now the default) |

### Problems found

1. **go-toolkit's image (CBZ) parser panics** on an archive entry with an unknown media
   type (`Thumbs.db`): nil dereference in `image.ImageParser.Parse`. It also sorts pages
   lexically (`1, 10, 11, 2, 3`) and ignores `ComicInfo.xml`. → `rwpm` is **EPUB-only**,
   wraps parsing in `recover`, and CBZ gets its own reader in M1 (S1.2.4/S1.4.5), as
   planned. Worth reporting upstream to readium/go-toolkit.
2. ts-toolkit leaves iframe sizing to the host (`.readium-navigator-iframe` needs
   `width/height: 100%`).
3. Two navigators sharing one container (React StrictMode double-mount in dev) break
   each other's frames and `load()` never resolves → one host element per navigator,
   always `destroy()` on cleanup.
4. The navigator waits on `requestAnimationFrame`, so it never finishes loading in a
   background/hidden tab. Automated checks must run in a visible or headless browser.

## Decision

Option 1. The Go server keeps go-toolkit for **EPUB → RWPM**; the web reader is a React
app built on `@readium/navigator` directly (Thorium Web stays a reference, not a fork,
because we need the Paper UI, our own API and auth). Flutter web (option 3) was not
chosen: it would add a Dart → JS → ts-toolkit layer for no gain over using ts-toolkit
directly, and the web library UI is easier to make responsive in plain web tech.

## Consequences

- Locator restoration is exact **within** the web reader; cross-platform drift is
  measured in ADR 0001 / S0.3.3.
- M1 builds its own CBZ pipeline (natural sort, ComicInfo, junk filtering, page
  resizing). go-toolkit is used only for EPUB.
- Production `rwpm` should stream resources with `Resource.Stream` and Range rather than
  reading whole resources into memory (fine for EPUB parts in the spike).
