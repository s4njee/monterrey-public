# Monterrey mobile

Run `make app-run` from the repository root with an Android device or emulator connected.
Android builds need API 37 and run on Android API 24 or later. For iOS, use Flutter's Swift
Package Manager support and an iOS 15 or later deployment target. See
[the project plan](../plan.md#m2--mobile-reader-mvp) for device verification status.

Complete first-run setup on the server's web page. In the mobile app, enter the server's
address and sign in. The Android emulator uses `10.0.2.2` for a server on the host machine.

- Open a book or choose **Download** in Book Detail to keep a copy on the device. Use
  **Read online** for comic page streaming.
- When the server is unreachable, pull to refresh to switch to the downloaded shelf.
- Tap the middle of a page to show the reader controls. Use the scrubber or Contents
  to jump, and **Aa** for appearance and text size. The comic settings also include
  page layout and reading direction.
- Device settings and downloads are scoped to your server and account. Reading progress,
  shelf status, highlights, notes, and collection membership sync across signed-in devices.
  Settings shows the last sync and any pending changes.
- Select text in an EPUB to highlight it or attach a note. Tap a highlight to edit its
  note, change its color, or delete it. Book Detail also lists saved notes.
- When another device is more than a page ahead or behind, choose **Jump** to use its
  position or **Stay** to keep reading from your current page.

Run `make app-test app-lint` from the repository root. The gallery tests keep the Paper and
Night design baselines, and the mobile data tests cover the HTTP contract, persisted
Locators, comic archive ordering, and offline sync replay.
