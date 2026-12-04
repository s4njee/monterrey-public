// Requires a disposable Monterrey server with the sample library.
// BROWSER=firefox|webkit selects another Playwright engine.
// M4_UPLOAD_FIXTURES points to the full sample library when Uploads is enabled.
// The server's starting library must omit the two files this test uploads.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { chromium, devices, firefox, webkit } from 'playwright-core'

const base = process.argv[2] ?? 'http://127.0.0.1:18084'
const out = process.argv[3]
const engine = process.env.BROWSER ?? 'chromium'
const uploadFixtures = process.env.M4_UPLOAD_FIXTURES
const browser = await { chromium, firefox, webkit }[engine].launch(
  engine === 'chromium' && process.env.CHROME ? { executablePath: process.env.CHROME } : {},
)
const ctx = await browser.newContext({ viewport: { width: 1440, height: 960 }, reducedMotion: 'reduce' })
const page = await ctx.newPage()
const password = 'a disposable m4 password'
const errors = []
page.on('pageerror', (error) => errors.push(`${page.url()}: ${error.stack ?? error.message}`))
if (out) mkdirSync(out, { recursive: true })

function button(name) { return page.getByRole('button', { name, exact: true }) }
// Reading settings are a sidebar on wide windows and a bottom sheet otherwise (backlog R1.1).
async function closeSettings(p = page) {
  const done = p.getByRole('complementary', { name: 'Reading settings' }).getByRole('button', { name: 'Done' })
  if (await done.count()) await done.click()
  else await p.getByRole('button', { name: 'Close dialog', exact: true }).click()
}
function link(name) { return page.getByRole('link', { name, exact: true }) }
async function screenshot(name, view = page) {
  if (out) await view.screenshot({ path: join(out, `${engine}-${name}.png`) })
}
async function atPage(number, total) {
  await page.getByText(`Page ${number} of ${total}`, { exact: true }).waitFor()
}
async function write(path, data) {
  const response = await ctx.request.put(base + path, { headers: { 'X-Monterrey-CSRF': '1' }, data })
  assert.equal(response.status(), 200, await response.text())
}
async function renderedChapter(text, view = page) {
  await view.waitForFunction((words) => [...document.querySelectorAll('iframe')].some((frame) =>
    frame.contentDocument?.body?.textContent?.includes(words)), text, { timeout: 15_000 })
}
async function selectExcerpt() {
  for (const frame of page.frames().slice(1)) {
    const p = frame.getByText(/Who that cares much to know/).first()
    if (!await p.count()) continue
    const box = await (await frame.frameElement()).boundingBox()
    const point = await p.evaluate((element) => {
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT)
      for (let text = walker.nextNode(); text; text = walker.nextNode()) {
        const at = text.textContent.indexOf('history of man')
        if (at < 0) continue
        const range = document.createRange()
        range.setStart(text, at)
        range.setEnd(text, at + 'history of man'.length)
        const rect = range.getClientRects()[0]
        if (rect?.width && rect.left >= 0 && rect.right < innerWidth && rect.top >= 0 && rect.bottom < innerHeight)
          return { left: rect.left, right: rect.right, y: rect.top + rect.height / 2 }
      }
    })
    if (!box || !point || box.x < 0 || box.x > 1440) continue
    await page.mouse.move(box.x + point.left + 1, box.y + point.y)
    await page.mouse.down()
    await page.mouse.move(box.x + point.right - 1, box.y + point.y, { steps: 12 })
    await page.mouse.up()
    assert.match(await frame.evaluate(() => window.getSelection()?.toString() ?? ''), /history of man/)
    return
  }
  throw new Error('The fixture excerpt was not on the visible page')
}

async function pinchComic(viewport) {
  const box = await viewport.boundingBox()
  assert(box)
  const session = await ctx.newCDPSession(page)
  await session.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 2 })
  const points = (half) => [1, -1].map((sign, id) => ({
    x: Math.round(box.x + box.width / 2 + half * sign),
    y: Math.round(box.y + box.height / 2),
    id,
  }))
  const touch = (type, touchPoints) => session.send('Input.dispatchTouchEvent', { type, touchPoints })
  await touch('touchStart', [points(50)[0]])
  await touch('touchStart', points(50))
  for (const half of [65, 80, 100, 120, 145]) await touch('touchMove', points(half))
  await touch('touchEnd', [])
  await page.waitForFunction(() => Number(document.querySelector('[data-zoom]')?.getAttribute('data-zoom')) > 2.6)
  await session.send('Emulation.setTouchEmulationEnabled', { enabled: false })
  await session.detach()
}

async function verifyUploads() {
  await link('Admin').click()
  await page.getByRole('heading', { name: 'Upload books' }).waitFor()
  const epub = 'edith-wharton_the-age-of-innocence.epub'
  const epubBytes = readFileSync(join(uploadFixtures, 'Books', epub))
  const payload = await page.evaluateHandle(({ name, base64 }) => {
    const transfer = new DataTransfer()
    const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0))
    transfer.items.add(new File([bytes], name, { type: 'application/epub+zip' }))
    return transfer
  }, { name: epub, base64: epubBytes.toString('base64') })
  try {
    await page.getByText('Drop EPUB or CBZ files here.', { exact: true }).dispatchEvent('drop', { dataTransfer: payload })
    await link(epub).waitFor()
  } finally {
    await payload.dispose()
  }
  await link(epub).click()
  await page.getByRole('heading', { name: 'The Age of Innocence', exact: true }).waitFor()
  await link('‹ Library').click()
  await link('Details for The Age of Innocence').waitFor()
  await link('Admin').click()

  const comic = 'Sample Series 002.cbz'
  const comicBytes = readFileSync(join(uploadFixtures, 'Comics', 'Sample Series', comic))
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), button('Choose files').click()])
  await chooser.setFiles([
    { name: comic, mimeType: 'application/vnd.comicbook+zip', buffer: comicBytes },
    { name: 'Duplicate.epub', mimeType: 'application/epub+zip', buffer: epubBytes },
  ])
  await link(comic).waitFor()
  await page.getByText('Duplicate.epub · this book already exists in the library', { exact: true }).waitFor()
  await screenshot('uploads')
  await link('Library').click()
  await link('Details for The Age of Innocence').waitFor()
}

async function verifyTablet(comicId) {
  const tablet = await browser.newContext(devices['iPad (gen 11)'])
  try {
    const touch = await tablet.newPage()
    touch.on('pageerror', (error) => errors.push(`${touch.url()}: ${error.stack ?? error.message}`))
    await touch.goto(base)
    await touch.getByLabel('Username').fill('m4reader')
    await touch.getByLabel('Password', { exact: true }).fill(password)
    await touch.getByRole('button', { name: 'Sign in', exact: true }).tap()
    const details = touch.getByRole('link', { name: 'Details for Middlemarch', exact: true })
    assert.ok(await details.evaluate((cover) =>
      getComputedStyle(cover.closest('ul')).gridTemplateColumns.split(' ').length) >= 3)
    await details.tap()
    await touch.getByRole('link', { name: 'Prelude', exact: true }).tap()
    await touch.getByText('Page 5 of 856', { exact: true }).waitFor()
    await renderedChapter('Who that cares much to know', touch)
    await touch.getByRole('button', { name: 'Next page', exact: true }).tap()
    await touch.waitForFunction(() => Number(document.querySelector('input[type="range"]')?.value) > 5)
    await touch.getByRole('button', { name: 'Reading settings', exact: true }).tap()
    await touch.getByRole('heading', { name: 'Reading settings', exact: true }).waitFor()
    assert(await touch.getByLabel('Reading columns').isDisabled())
    await closeSettings(touch)
    await screenshot('ipad-epub', touch)

    await touch.setViewportSize({ width: 1180, height: 820 })
    await touch.goto(`${base}/read/${comicId}?restart=1`)
    await touch.getByText('Page 1 of 8', { exact: true }).waitFor()
    await touch.getByRole('button', { name: 'Next page', exact: true }).tap()
    await touch.getByText('Page 2 of 8', { exact: true }).waitFor()
    await touch.getByRole('button', { name: 'Reading settings', exact: true }).tap()
    await touch.getByLabel('Comic layout').selectOption('spread')
    await closeSettings(touch)
    await touch.locator('[data-paired]').waitFor()
    assert.equal(await touch.locator('[data-paired] img').count(), 2)
    await screenshot('ipad-comic', touch)
  } finally {
    await tablet.close()
  }
}

try {
  const { needsSetup } = await (await ctx.request.get(base + '/api/setup')).json()
  await page.goto(base + '/')
  await page.getByRole('heading', { name: needsSetup ? 'Welcome' : 'Sign in' }).waitFor()
  await page.getByLabel('Username').fill('m4reader')
  await page.getByLabel('Password', { exact: true }).fill(password)
  if (needsSetup) await page.getByLabel('Confirm password').fill(password)
  await button(needsSetup ? 'Create account' : 'Sign in').click()
  await page.getByRole('heading', { name: 'Library' }).waitFor()
  if (uploadFixtures) await verifyUploads()

  const detailsLink = link('Details for Middlemarch')
  await detailsLink.waitFor()
  const detail = await detailsLink.getAttribute('href')
  assert(detail)
  const id = detail.split('/').at(-1)
  const book = '/api/books/' + id
  const annotations = await (await ctx.request.get(base + book + '/highlights')).json()
  for (const { id, updatedAt, value } of annotations) {
    if (value.note?.startsWith('M4 note in '))
      await write(book + '/highlights/' + id, { deleted: true, updatedAt: Math.max(Date.now(), updatedAt + 1) })
  }

  const columns = () => detailsLink.evaluate((element) =>
    getComputedStyle(element.closest('ul')).gridTemplateColumns.split(' ').length)
  // The grid fits as many columns as the cover size slider allows.
  const standard = await columns()
  assert.ok(standard >= 6, `${standard} columns at 1440 px`)
  await screenshot('library-wide')
  const coverSize = page.getByRole('slider', { name: 'Cover size' })
  await coverSize.focus()
  await page.keyboard.press('End')
  const largest = await columns()
  await page.keyboard.press('Home')
  const smallest = await columns()
  assert.ok(largest < standard && smallest > standard, `columns: ${largest} < ${standard} < ${smallest}`)
  await page.evaluate(() => localStorage.removeItem('monterrey.coverWidth'))
  await page.reload()
  await detailsLink.waitFor()
  assert.equal(await columns(), standard, 'back to the default size')
  await page.setViewportSize({ width: 800, height: 900 })
  assert.ok((await columns()) < standard, 'a narrower window fits fewer covers')
  await screenshot('library-tablet')
  await page.setViewportSize({ width: 1440, height: 960 })

  await button('Search library').click()
  await page.getByRole('searchbox', { name: 'Search books' }).fill('Middlem')
  await page.waitForFunction(() => document.querySelectorAll('a[aria-label^="Details for "]').length === 1)
  await detailsLink.click()
  await page.getByRole('heading', { name: 'Middlemarch' }).waitFor()
  await screenshot('detail')
  await write(book + '/state', { status: '' })
  await page.reload()
  await page.getByRole('heading', { name: 'Middlemarch' }).waitFor()
  await page.getByLabel('Book actions').click()
  await button('Mark as want to read').click()
  await page.getByText('Marked as Want to read.', { exact: true }).waitFor()
  await page.getByLabel('Add to collection').fill('M4 book club')
  await button('Add book').click()
  await page.getByText('Added to M4 book club.', { exact: true }).waitFor()
  await link('‹ Library').click()
  await button('Want to read').click()
  await detailsLink.waitFor()
  await button('Collections').click()
  await page.getByRole('button', { name: /M4 book club/ }).click()
  await detailsLink.click()
  await page.getByRole('heading', { name: 'Middlemarch' }).waitFor()
  await link('Prelude').click()
  await atPage(5, 856)
  await renderedChapter('Who that cares much to know')

  await selectExcerpt()
  await button('Note').click()
  await page.getByLabel('Note', { exact: true }).fill(`M4 note in ${engine}`)
  await button('Save').click()
  await button('Notes').click()
  await page.getByText(`M4 note in ${engine}`, { exact: true }).waitFor()
  await page.keyboard.press('Escape')
  await button('Next page').click()
  await page.waitForFunction(() => Number(document.querySelector('input[type="range"]')?.value) > 5)
  await page.keyboard.press('a')
  await page.getByRole('heading', { name: 'Reading settings' }).waitFor()
  await page.getByLabel('Reading columns').selectOption('2')
  await page.getByRole('radiogroup', { name: 'Page colour' }).getByRole('radio', { name: /Night/ }).click()
  // Wide windows show reading settings as a sidebar beside the page (backlog R1.1).
  await closeSettings()
  await page.locator('[data-columns="2"]').waitFor()
  await page.locator('[data-theme="paper-night"]').first().waitFor()
  await screenshot('epub-night')
  await page.keyboard.press('t')
  await page.getByRole('heading', { name: 'Contents' }).waitFor()
  await button('Book II: Old and Young').click()
  await page.waitForFunction(() => Number(document.querySelector('input[type="range"]')?.value) > 50)
  const jumped = Number(await page.getByRole('slider', { name: 'Go to page' }).inputValue())
  await link('Back to book details').click()
  await page.getByRole('heading', { name: 'Middlemarch' }).waitFor()
  let saved
  for (let attempt = 0; attempt < 20; attempt++) {
    saved = await (await ctx.request.get(base + book + '/progress')).json()
    if (saved.locator?.locations?.position === jumped) break
    await page.waitForTimeout(100)
  }
  assert.equal(saved.locator?.locations?.position, jumped)
  await page.goto(base + '/read/' + id)
  await page.waitForFunction((position) => {
    const slider = document.querySelector('input[type="range"]')
    return !slider?.disabled && Math.abs(Number(slider?.value) - position) <= 1
  }, jumped)

  await page.goto(base + '/')
  const comicLink = link('Details for Sample Series #1: The First One')
  const comicDetail = await comicLink.getAttribute('href')
  assert(comicDetail)
  await comicLink.click()
  await page.getByRole('heading', { name: 'Sample Series #1: The First One' }).waitFor()
  const comicId = comicDetail.split('/').at(-1)
  await page.goto(`${base}/read/${comicId}?restart=1`)
  await atPage(1, 8)
  const first = page.getByRole('img', { name: 'Comic page 1', exact: true })
  await first.waitFor()
  assert(/\bw=\d+/.test(await first.getAttribute('src')))
  await button('Next page').click()
  await atPage(2, 8)

  const viewport = page.locator('[data-zoom]')
  await viewport.hover()
  await page.mouse.wheel(0, 170)
  await atPage(3, 8)
  await page.keyboard.press('ArrowLeft')
  await atPage(2, 8)
  await viewport.click()
  await page.keyboard.press('Space')
  await atPage(3, 8)
  await page.keyboard.press('Shift+Space')
  await atPage(2, 8)
  await page.keyboard.press('PageUp')
  await atPage(1, 8)
  await page.keyboard.press('ArrowRight')
  await atPage(2, 8)
  if (await page.evaluate(() => document.fullscreenEnabled)) {
    await page.keyboard.press('f')
    await page.waitForFunction(() => document.fullscreenElement !== null)
    await page.keyboard.press('f')
    await page.waitForFunction(() => document.fullscreenElement === null)
  }
  await page.keyboard.down('Control')
  await page.mouse.wheel(0, -170)
  await page.keyboard.up('Control')
  await page.waitForFunction(() => Number(document.querySelector('[data-zoom]')?.getAttribute('data-zoom')) > 1)

  await page.keyboard.press('a')
  await page.getByLabel('Comic layout').selectOption('spread')
  await closeSettings()
  await page.locator('[data-paired]').waitFor()
  assert.equal(await page.locator('[data-paired] img').count(), 2)
  await screenshot('comic-spread')
  await page.keyboard.press('PageDown')
  await atPage(3, 8)
  if (engine === 'chromium') await pinchComic(viewport)

  await page.keyboard.press('a')
  await page.getByLabel('Comic layout').selectOption('scroll')
  await closeSettings()
  await page.locator('[data-layout="scroll"]').waitFor()
  const scrubber = page.getByRole('slider', { name: 'Go to page' })
  await scrubber.focus()
  await page.keyboard.press('End')
  await atPage(8, 8)
  await button('Mark as finished').click()
  await page.waitForFunction(async (id) => {
    const response = await fetch('/api/books/' + id)
    return response.ok && (await response.json()).state.status === 'finished'
  }, comicId)
  if (engine === 'webkit') await verifyTablet(comicId)
  await page.goto(base + '/')
  await button('Sign out').click()
  await page.getByRole('heading', { name: 'Sign in' }).waitFor()
  assert.equal((await ctx.request.get(base + '/api/me')).status(), 401)
  assert.deepEqual(errors, [])
  console.log(`M4 smoke passed in ${engine} ${browser.version()}`)
} finally {
  await browser.close()
}
