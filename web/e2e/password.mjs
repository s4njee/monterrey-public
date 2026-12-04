// Change password on the Account/Admin page, against a disposable server.
//
//   node e2e/password.mjs http://localhost:18091 [screenshot-dir]
import assert from 'node:assert/strict'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium, request } from 'playwright-core'

const base = process.argv[2] ?? 'http://localhost:18091'
const out = process.argv[3]
if (out) mkdirSync(out, { recursive: true })
const first = 'first password 123'
const second = 'second password 456'
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/usr/bin/google-chrome-stable' })
const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } })
const page = await ctx.newPage()
const errors = []
page.on('pageerror', (e) => errors.push(e.message))
const ok = (msg) => console.log('ok  ', msg)
const shot = async (name) => { if (out) await page.screenshot({ path: join(out, name + '.png'), fullPage: true }) }

try {
  // First-run setup in this browser (or sign in if an earlier run did it).
  let res = await ctx.request.post(base + '/api/setup', { data: { username: 'pat', password: first, client: 'web' } })
  if (res.status() === 409) res = await ctx.request.post(base + '/api/auth/login', { data: { username: 'pat', password: first, client: 'web' } })
  assert.ok(res.ok(), await res.text())
  // A second device, which the change must sign out.
  const device = await request.newContext()
  const login = await device.post(base + '/api/auth/login', { data: { username: 'pat', password: first, client: 'device', deviceName: 'Tablet', platform: 'android' } })
  const { token } = await login.json()
  assert.ok(token)

  await page.goto(base + '/admin')
  const form = page.getByRole('form', { name: 'Change password' })
  await form.waitFor()
  const fill = async (current, next, confirm) => {
    await form.getByLabel('Current password').fill(current)
    await form.getByLabel('New password', { exact: true }).fill(next)
    await form.getByLabel('Confirm new password').fill(confirm)
    await form.getByRole('button', { name: 'Change password' }).click()
  }

  await fill('not my password', second, second)
  await form.getByRole('alert').filter({ hasText: 'Current password is wrong.' }).waitFor()
  assert.equal(await page.getByRole('heading', { name: 'Sign in' }).count(), 0, 'a wrong password must not sign out')
  ok('wrong current password: inline error, still signed in')

  await fill(first, second, 'something else entirely')
  await form.getByRole('alert').filter({ hasText: 'don’t match' }).waitFor()
  ok('mismatched confirmation caught before the server')

  await fill(first, second, second)
  await page.getByRole('status').filter({ hasText: 'Password changed.' }).waitFor()
  await shot('password-changed')
  assert.equal(await form.getByLabel('Current password').inputValue(), '', 'fields are cleared')
  ok('changed: notice shown, fields cleared')

  await page.reload()
  await page.getByRole('form', { name: 'Change password' }).waitFor()
  ok('this browser is still signed in after a reload')

  const me = await device.get(base + '/api/me', { headers: { Authorization: `Bearer ${token}` } })
  assert.equal(me.status(), 401, 'the other device is signed out')
  const anon = await request.newContext()
  assert.equal((await anon.post(base + '/api/auth/login', { data: { username: 'pat', password: first } })).status(), 401)
  assert.equal((await anon.post(base + '/api/auth/login', { data: { username: 'pat', password: second } })).status(), 200)
  ok('other device signed out; only the new password works')

  assert.deepEqual(errors, [])
  console.log('Password change checks passed')
} finally {
  await browser.close()
}
