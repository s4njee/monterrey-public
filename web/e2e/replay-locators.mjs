// Spike S0.3.3 (android -> web): open the web reader at each Locator the Android app
// produced and report where the web lands.
//
//   node e2e/replay-locators.mjs ../docs/spikes/out/locators-android.json [baseUrl]
import { readFileSync, writeFileSync } from 'node:fs'
import { chromium } from 'playwright-core'

const file = process.argv[2]
const base = process.argv[3] ?? 'http://localhost:18080'
const bookId = Buffer.from('Books/george-eliot_middlemarch.epub').toString('base64url')
const { rows } = JSON.parse(readFileSync(file, 'utf8'))
// Locators Android produced itself after landing (from the web->android pass).
const android = rows.filter((r) => r.kind === 'web->android' && r.restored).map((r) => r.restored)

const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/usr/bin/google-chrome-stable' })
const page = await browser.newPage({ viewport: { width: 1024, height: 768 } })
const results = []
for (const loc of android) {
  await page.goto(`${base}/spike/reader?${new URLSearchParams({ id: bookId, loc: JSON.stringify(loc) })}`)
  await page.waitForFunction(() => window.__nav?.currentLocator, null, { timeout: 30_000 })
  await page.waitForTimeout(500)
  const web = await page.evaluate(() => window.__nav.currentLocator.serialize())
  const row = {
    androidHref: loc.href,
    webHref: web.href,
    sameHref: loc.href === web.href,
    androidPosition: loc.locations.position,
    webPosition: web.locations.position,
    androidProgression: loc.locations.progression,
    webProgression: web.locations.progression,
  }
  results.push(row)
  console.log(`${loc.href.split('/').pop()}: android pos ${row.androidPosition} -> web pos ${row.webPosition}`)
}
await browser.close()
writeFileSync(file.replace('locators-android', 'locators-android-to-web'), JSON.stringify(results, null, 2))
const bad = results.filter((r) => !r.sameHref || Math.abs(r.webPosition - r.androidPosition) > 1)
console.log(`${results.length - bad.length}/${results.length} within one position`)
process.exit(bad.length ? 1 : 0)
