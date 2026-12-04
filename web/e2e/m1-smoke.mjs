// M1 smoke test against a running server (fresh data dir, sample library).
//
//   node e2e/m1-smoke.mjs http://localhost:18090 ../docs/m1/out
//
// Browser: first-run setup -> library with covers -> admin page.
// API (device token): login, list, detail, ranged download, resized comic page, manifest.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from 'playwright-core'

const base = process.argv[2] ?? 'http://localhost:18090'
const out = process.argv[3] ?? '../docs/m1/out'
const password = 'paper and ink 1871'
mkdirSync(out, { recursive: true })

const check = (cond, msg) => {
  if (!cond) {
    console.error('FAIL:', msg)
    process.exit(1)
  }
  console.log('ok  ', msg)
}

const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/usr/bin/google-chrome-stable' })
const page = await browser.newPage({ viewport: { width: 1180, height: 900 } })
page.on('pageerror', (e) => console.error('pageerror:', e.message))

// 1. First run shows only the setup page.
await page.goto(base + '/')
await page.getByRole('heading', { name: 'Welcome' }).waitFor()
await page.screenshot({ path: join(out, '1-setup.png') })
await page.getByLabel('Username').fill('ada')
await page.getByLabel('Password', { exact: true }).fill(password)
await page.getByLabel('Confirm password').fill(password)
await page.getByRole('button', { name: 'Create account' }).click()

// 2. Library with real covers.
await page.getByRole('heading', { name: 'Library' }).waitFor()
await page.waitForFunction(() => document.querySelectorAll('img').length >= 10)
await page.waitForLoadState('networkidle')
const covers = await page.$$eval('img', (imgs) => imgs.filter((i) => i.complete && i.naturalWidth > 0).length)
check(covers >= 10, `library shows ${covers} cover images`)
await page.screenshot({ path: join(out, '2-library.png'), fullPage: true })

// 3. Admin page: libraries, unreadable file, users, devices.
await page.getByRole('link', { name: 'Admin' }).click()
await page.getByRole('heading', { name: 'Libraries' }).waitFor()
await page.getByText('/books/Comics').waitFor() // table rows load after the heading
const adminText = await page.textContent('main')
check(adminText.includes('/books/Books') && adminText.includes('/books/Comics'), 'admin lists both libraries')
check(/1 file\(s\) could not be read/.test(adminText), 'admin reports the corrupt file')
await page.getByLabel('New username').fill('bob')
await page.getByLabel('New password').fill('another long password')
await page.getByRole('button', { name: 'Add reader' }).click()
await page.getByText('Created bob.').waitFor()
await page.getByRole('button', { name: 'Rescan now' }).click()
await page.getByText('Rescan started.').waitFor()
await page.screenshot({ path: join(out, '3-admin.png'), fullPage: true })

// 4. Night theme.
await page.getByRole('link', { name: 'Library' }).click()
await page.getByRole('button', { name: 'Switch theme' }).click() // system -> night
await page.waitForTimeout(400)
await page.screenshot({ path: join(out, '4-library-night.png'), fullPage: true })
await browser.close()

// 5. Device API.
const j = async (method, path, body, token, expect = 200) => {
  const res = await fetch(base + path, {
    method,
    headers: { ...(body ? { 'Content-Type': 'application/json' } : {}), ...(token ? { Authorization: 'Bearer ' + token } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  })
  check(res.status === expect, `${method} ${path} -> ${res.status}`)
  return res
}
const login = await (await j('POST', '/api/auth/login', { username: 'bob', password: 'another long password', client: 'device', deviceName: 'Pixel', platform: 'android' })).json()
const tok = login.token
const list = await (await j('GET', '/api/books?sort=title&limit=100', null, tok)).json()
check(list.total === 16, `bob sees ${list.total} books`)
const mm = list.items.find((b) => b.title === 'Middlemarch')
const comic = list.items.find((b) => b.format === 'cbz' && b.pageCount === 8)
const detail = await (await j('GET', '/api/books/' + mm.id, null, tok)).json()
check(detail.contents.length > 5 && detail.minutesLeft > 1000, `detail: ${detail.contents.length} contents, ${detail.minutesLeft} min left`)
const ranged = await fetch(base + '/api/books/' + mm.id + '/file', { headers: { Authorization: 'Bearer ' + tok, Range: 'bytes=100-199' } })
check(ranged.status === 206 && (await ranged.arrayBuffer()).byteLength === 100, 'ranged download returns 206 with 100 bytes')
const t0 = Date.now()
const pg = await fetch(base + '/api/books/' + comic.id + '/pages/0?w=640', { headers: { Authorization: 'Bearer ' + tok } })
const pgMs = Date.now() - t0
check(pg.status === 200 && pg.headers.get('content-type') === 'image/jpeg', `resized comic page in ${pgMs} ms`)
check(pgMs < 300, 'first comic page under 300 ms')
const man = await (await j('GET', '/api/books/' + mm.id + '/pub/manifest.json', null, tok)).json()
check(man.readingOrder.length > 90, `manifest with ${man.readingOrder.length} reading-order items`)
await j('GET', '/api/admin/users', null, tok, 403)
console.log('all M1 smoke checks passed; screenshots in', out)
