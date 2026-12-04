// Spike S0.3.2 / S0.3.3 (web half): drive the Readium web reader headlessly.
//
//   node e2e/spike-reader.mjs [baseUrl] [outDir]
//
// Needs the server running with MONTERREY_SPIKE_LIBRARY (see docs/spikes/README.md).
// For 5 positions spread through Middlemarch it records the Locator, then reopens
// the reader from that Locator and checks it lands on the same position and text.
// Writes locators-web.json and screenshots to outDir.
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from 'playwright-core'

const base = process.argv[2] ?? 'http://localhost:18080'
const outDir = process.argv[3] ?? '../docs/spikes/out'
const chrome = process.env.CHROME ?? '/usr/bin/google-chrome-stable'
const bookId = Buffer.from('Books/george-eliot_middlemarch.epub').toString('base64url')
const targets = [0.02, 0.2, 0.45, 0.7, 0.95] // fractions of the book

mkdirSync(outDir, { recursive: true })
const browser = await chromium.launch({ executablePath: chrome, headless: true })
const page = await browser.newPage({ viewport: { width: 1024, height: 768 } })
page.on('pageerror', (e) => console.error('pageerror:', e.message))

async function openReader(loc) {
  const q = new URLSearchParams({ id: bookId })
  if (loc) q.set('loc', JSON.stringify(loc))
  const t0 = Date.now()
  await page.goto(`${base}/spike/reader?${q}`)
  await page.waitForFunction(() => window.__nav?.currentLocator, null, { timeout: 30_000 })
  return Date.now() - t0
}

const current = () => page.evaluate(() => ({ locator: window.__nav.currentLocator.serialize() }))

const results = { book: 'Middlemarch', engine: 'readium ts-toolkit', positions: [] }
const firstLoadMs = await openReader()
const total = await page.evaluate(() => window.__nav.positions?.length ?? 0)
results.firstLoadMs = firstLoadMs
results.totalPositions = total

for (const [i, frac] of targets.entries()) {
  // Jump via the positions list (what a scrubber would do), then record where we are.
  await page.evaluate((f) => {
    const nav = window.__nav
    const target = nav.positions[Math.floor(f * (nav.positions.length - 1))]
    return new Promise((res) => nav.go(target, false, res))
  }, frac)
  await page.waitForTimeout(600)
  const here = await current()
  await page.screenshot({ path: join(outDir, `web-${i}-at-${Math.round(frac * 100)}pct.png`) })

  // Re-open from the saved Locator and compare.
  const reopenMs = await openReader(here.locator)
  await page.waitForTimeout(600)
  const back = await current()
  const a = here.locator.locations
  const b = back.locator.locations
  results.positions.push({
    target: frac,
    saved: here.locator,
    restored: back.locator,
    reopenMs,
    sameHref: here.locator.href === back.locator.href,
    positionDelta: (b.position ?? 0) - (a.position ?? 0),
    progressionDelta: +((b.progression ?? 0) - (a.progression ?? 0)).toFixed(4),
  })
  console.log(
    `${Math.round(frac * 100)}%: pos ${a.position} -> ${b.position}, ` +
      `${here.locator.href.split('/').pop()} sameHref=${here.locator.href === back.locator.href}`,
  )
}

// Theme switch check (Night) for a screenshot.
await page.selectOption('select[aria-label="Theme"]', 'night')
await page.waitForTimeout(500)
await page.screenshot({ path: join(outDir, 'web-night.png') })

writeFileSync(join(outDir, 'locators-web.json'), JSON.stringify(results, null, 2))
console.log(`first load ${firstLoadMs} ms, ${total} positions; wrote ${outDir}/locators-web.json`)
await browser.close()

const bad = results.positions.filter((p) => !p.sameHref || Math.abs(p.positionDelta) > 1)
if (bad.length) {
  console.error(`${bad.length} position(s) did not restore within one page`)
  process.exit(1)
}
