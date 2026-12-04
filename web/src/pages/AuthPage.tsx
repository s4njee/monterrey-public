import { useState, type FormEvent } from 'react'
import { api, ApiError, type User } from '../api'
import styles from './pages.module.css'

/** First-run setup (no users yet) or sign-in. */
export function AuthPage({ mode, onDone }: { mode: 'setup' | 'signin'; onDone: (u: User) => void }) {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const setup = mode === 'setup'

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (setup && password !== confirm) {
      setError('The passwords don’t match.')
      return
    }
    setBusy(true)
    setError('')
    try {
      const res = await api<{ user: User }>('POST', setup ? '/api/setup' : '/api/auth/login', {
        username,
        password,
        client: 'web',
      })
      onDone(res.user)
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Can’t reach the server.')
    } finally {
      setBusy(false)
    }
  }

  return (
    <main className={styles.authPage}>
      <form className={styles.card} onSubmit={submit}>
        <div className={`t-eyebrow ${styles.accent}`}>Monterrey</div>
        <h1 className="t-detail-title">{setup ? 'Welcome' : 'Sign in'}</h1>
        <p className={`t-body ${styles.secondary}`}>
          {setup
            ? 'Create the administrator account for this library. You can add other readers afterwards.'
            : 'Sign in to your library.'}
        </p>
        <label className={styles.field}>
          <span className="t-label">Username</span>
          <input
            autoFocus
            autoComplete="username"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            required
            pattern="[A-Za-z0-9._\-]{2,32}"
            title="2–32 letters, digits, '.', '_' or '-'"
          />
        </label>
        <label className={styles.field}>
          <span className="t-label">Password</span>
          <input
            type="password"
            autoComplete={setup ? 'new-password' : 'current-password'}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
            minLength={setup ? 10 : undefined}
          />
        </label>
        {setup && (
          <label className={styles.field}>
            <span className="t-label">Confirm password</span>
            <input type="password" autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} required />
          </label>
        )}
        {error && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
        <button className={styles.primary} disabled={busy}>
          {setup ? 'Create account' : 'Sign in'}
        </button>
      </form>
    </main>
  )
}
