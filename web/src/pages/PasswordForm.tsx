// Change your own password (Account/Admin page). The server signs out every session and
// device when the password changes, so this browser signs straight back in with the new
// one; only the user's other devices and browsers have to sign in again.
import { useId, useState, type FormEvent } from 'react'
import { api, ApiError, type User } from '../api'
import styles from './pages.module.css'

export const minPasswordLength = 10

export function PasswordForm({ me, onChanged }: { me: User; onChanged: (message: string) => void }) {
  const [current, setCurrent] = useState('')
  const [next, setNext] = useState('')
  const [confirm, setConfirm] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const id = useId()

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (next.length < minPasswordLength) {
      setError(`The new password must be at least ${minPasswordLength} characters.`)
      return
    }
    if (next !== confirm) {
      setError('The new passwords don’t match.')
      return
    }
    setBusy(true)
    setError('')
    try {
      await api('POST', '/api/me/password', { current, new: next })
    } catch (err) {
      setError(err instanceof ApiError ? sentence(err.message) : 'Can’t reach the server.')
      setBusy(false)
      return
    }
    try {
      await api('POST', '/api/auth/login', { username: me.username, password: next, client: 'web' })
    } catch {
      // Changed, but this browser is signed out too: show the sign-in page.
      window.dispatchEvent(new Event('monterrey:session-expired'))
      return
    }
    setCurrent('')
    setNext('')
    setConfirm('')
    setBusy(false)
    onChanged('Password changed. Your other devices and browsers were signed out.')
  }

  return (
    <form className={styles.passwordForm} onSubmit={submit} aria-label="Change password">
      {/* Lets password managers file the new password under the right account. */}
      <input type="text" autoComplete="username" value={me.username} readOnly hidden />
      <label className={styles.field}>
        <span className="t-label">Current password</span>
        <input type="password" autoComplete="current-password" value={current} required
          onChange={(e) => setCurrent(e.target.value)} disabled={busy} />
      </label>
      <div className={styles.field}>
        <label className="t-label" htmlFor={`${id}-new`}>New password</label>
        <input id={`${id}-new`} type="password" autoComplete="new-password" value={next} required
          minLength={minPasswordLength} aria-describedby={`${id}-hint`} onChange={(e) => setNext(e.target.value)}
          disabled={busy} />
        <span id={`${id}-hint`} className={styles.hint}>At least {minPasswordLength} characters.</span>
      </div>
      <label className={styles.field}>
        <span className="t-label">Confirm new password</span>
        <input type="password" autoComplete="new-password" value={confirm} required
          onChange={(e) => setConfirm(e.target.value)} disabled={busy} />
      </label>
      {error && <p className={styles.error} role="alert">{error}</p>}
      <div>
        <button className={styles.secondaryButton} disabled={busy}>{busy ? 'Changing…' : 'Change password'}</button>
      </div>
    </form>
  )
}

/** "current password is wrong" → "Current password is wrong." */
function sentence(message: string) {
  const text = message.charAt(0).toUpperCase() + message.slice(1)
  return /[.!?]$/.test(text) ? text : text + '.'
}
