# ADR 0004 — Reading sync

**Status** Accepted for M3, 2026-11-23.

Mobile readers write their position, open activity, shelf status, highlights, and
collection membership to SQLite before contacting the server. The local write and
its outbox entry share a transaction. The outbox keeps the latest pending revision
for each field or object. It survives a restart, an unavailable server, and token
revocation. Migration from M2 seeds the outbox with saved positions, statuses,
open activity, and collection membership.

## Conflicts

- Each progress, status, or open field has its own clock. A highlight and a
  collection membership each have one clock. Clocks are client Unix milliseconds.
  The most recent timestamp wins, and the first accepted write wins a tie.
- The server records when it accepted progress and derives device identity from
  the authenticated token. Timestamps more than five minutes ahead of the server
  clock are rejected. Existing clients can still update status using the server
  clock by omitting the timestamp.
- Deletions of highlights and memberships keep their timestamps as tombstones.
  A delayed edit with an older timestamp leaves the tombstone in place.
- When a newer remote Locator differs by more than one Readium position, the app
  opens at the local position and offers **Jump** and **Stay**. Jump adopts the
  remote revision locally. Stay publishes the reader’s current position with a
  newer clock. An unresolved offer holds local page updates back from sync.

## Delivery

The server commits a book change and its feed revision in one transaction.
`GET /api/sync?since=` returns changed revisions ordered by a monotonic cursor.
The feed keeps the latest revision per entity, including tombstones. Each client
commits a page and the new cursor together. Mobile acknowledges an outbox revision
after its write and a successful pull. A concurrent local replacement survives the
older acknowledgement. A lost response can safely lead to a replay of the same
timestamp. Rejected or unavailable writes retry with backoff.

Mobile sends ordinary progress updates no more than once per ten seconds per book.
Closing or backgrounding the reader requests a flush. Opening a book fetches
progress, and the app pulls when the library is refreshed, the app returns to the
foreground, and periodically while active. Settings displays the last successful
pull and the remaining pending entries.

## Annotation portability

Annotations carry a Readium Locator with the publication resource and the
selected text, plus surrounding text when available. The Android and browser
readers apply those Locators through their Readium decoration APIs. The existing
browser EPUB navigator is available from the signed-in shelf for M3
interoperability. M4 covers the full web library and reader.

The Android tablet emulator and Chromium are the verified targets for M3.
The iOS runtime and physical Android validation remain tracked in S2.0.1.
