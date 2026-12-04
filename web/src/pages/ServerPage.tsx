// Monterrey Desktop's Server page (desktop D2): find and sign in to a Monterrey
// server, see whether it's syncing, sync now and sign out. The desktop core does
// the work (desktop/core/src/server.rs); this page only shows it.
import { useEffect, useState, type FormEvent } from 'react'
import { ApiError } from '../api'
import {
  discoverServers, libraryChanged, serverStatus, signIn, signOut, syncNow,
  type FoundServer, type ServerStatus,
} from '../platform'
import styles from './pages.module.css'

function navigate(path: string) {
  history.pushState(null, '', path)
  dispatchEvent(new PopStateEvent('popstate'))
}

function ago(ms: number, now = Date.now()) {
  if (!ms) return 'not yet'
  const seconds = Math.max(0, Math.round((now - ms) / 1000))
  if (seconds < 45) return 'just now'
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return `${minutes} min ago`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `${hours} h ago`
  return new Date(ms).toLocaleDateString()
}

export function ServerPage({ back, onChange }: { back: string; onChange?: (status: ServerStatus) => void }) {
  const [status, setStatus] = useState<ServerStatus>()
  const [error, setError] = useState('')

  function update(next: ServerStatus) {
    setStatus(next)
    onChange?.(next)
  }

  useEffect(() => {
    let live = true
    const load = () => serverStatus()
      .then((s) => { if (live) { setStatus(s); onChange?.(s) } })
      .catch((e) => { if (live) setError((e as Error).message) })
    void load()
    const timer = window.setInterval(() => { void load() }, 5000)
    return () => {
      live = false
      window.clearInterval(timer)
    }
  }, [onChange])

  return <>
    <header className={styles.header}>
      <h1 className="t-screen-title">Server</h1>
      <nav className={styles.headerActions} aria-label="Server controls">
        <a href={back} className={`t-tab ${styles.navLink}`} onClick={(e) => {
          if (!e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey) { e.preventDefault(); navigate(back) }
        }}>Library</a>
      </nav>
    </header>
    <div className={styles.rule} />
    <section className={styles.serverPanel}>
      {error && <p className={styles.error} role="alert">{error}</p>}
      {!status ? <p className={styles.shelfStatus} role="status">Loading…</p>
        : status.state === 'signed-out' || status.state === 'expired'
          ? <Connect status={status} onSignedIn={(s) => { update(s); libraryChanged() }} />
          : <Account status={status} onChange={update} />}
    </section>
  </>
}

function Connect({ status, onSignedIn }: { status: ServerStatus; onSignedIn: (s: ServerStatus) => void }) {
  const again = status.state === 'expired' ? status.account : null
  const [found, setFound] = useState<FoundServer[]>([])
  const [browseError, setBrowseError] = useState('')
  const [address, setAddress] = useState(again?.address ?? '')
  const [name, setName] = useState(again?.name ?? '')
  const [username, setUsername] = useState(again?.username ?? '')
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    let live = true
    const look = () => discoverServers()
      .then((r) => { if (live) { setFound(r.servers); setBrowseError(r.error) } })
      .catch(() => {})
    void look()
    const timer = window.setInterval(() => { void look() }, 2000)
    return () => {
      live = false
      window.clearInterval(timer)
    }
  }, [])

  async function submit(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError('')
    try {
      onSignedIn(await signIn({ address, name, username, password }))
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Monterrey couldn’t sign in.')
    } finally {
      setBusy(false)
      setPassword('')
    }
  }

  return <form className={styles.serverForm} onSubmit={submit}>
    <div>
      <h2 className="t-section-title">{again ? `Sign in to ${again.name} again` : 'Connect to a Monterrey server'}</h2>
      <p className={`t-body ${styles.secondary}`}>{again
        ? 'The server signed this computer out. Your reading here is kept and syncs once you sign in.'
        : 'Read your server’s library here, download books for offline reading, and keep your place, highlights and settings in sync with your other devices.'}</p>
    </div>
    {!again && <div className={styles.foundServers}>
      <span className={`t-eyebrow ${styles.tertiary}`}>On this network</span>
      {found.length ? <ul>
        {found.map((s) => <li key={s.address}>
          <button type="button" aria-pressed={address === s.address}
            onClick={() => { setAddress(s.address); setName(s.name) }}>
            <span>{s.name}</span><span>{s.label}</span>
          </button>
        </li>)}
      </ul> : <p className={`t-body ${styles.secondary}`} role="status">
        {browseError || 'Looking for servers… You can also type an address below.'}
      </p>}
    </div>}
    <label className={styles.field}>
      <span className="t-label">Server address</span>
      <input value={address} required placeholder="192.168.1.10:8080 or books.example.com"
        autoComplete="url" spellCheck={false} readOnly={Boolean(again)}
        onChange={(e) => { setAddress(e.target.value); setName('') }} />
    </label>
    <label className={styles.field}>
      <span className="t-label">Username</span>
      <input value={username} required autoComplete="username" spellCheck={false}
        onChange={(e) => setUsername(e.target.value)} />
    </label>
    <label className={styles.field}>
      <span className="t-label">Password</span>
      <input type="password" value={password} required autoComplete="current-password"
        onChange={(e) => setPassword(e.target.value)} />
    </label>
    {error && <p className={styles.error} role="alert">{error}</p>}
    <button className={styles.primary} disabled={busy}>{busy ? 'Signing in…' : 'Sign in'}</button>
    <p className={`t-caption ${styles.tertiary}`}>
      The sign-in is kept in your system keychain. Books on this computer stay private: only books the server also has are synced.
    </p>
  </form>
}

function Account({ status, onChange }: { status: ServerStatus; onChange: (s: ServerStatus) => void }) {
  const account = status.account!
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [confirming, setConfirming] = useState(false)

  async function run(action: () => Promise<ServerStatus>) {
    setBusy(true)
    setError('')
    try {
      onChange(await action())
      libraryChanged()
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setBusy(false)
    }
  }

  const state = status.state === 'online' ? `Synced ${ago(status.lastSyncedAt)}`
    : status.state === 'offline' ? 'Offline: changes are kept and sent when the server is back'
    : 'Connecting…'
  return <div className={styles.serverForm}>
    <div>
      <h2 className="t-section-title">{account.name}</h2>
      <p className={`t-body ${styles.secondary}`}>{account.label} · signed in as {account.username}</p>
    </div>
    <dl className={styles.bookStats}>
      <div><dt>Books on the server</dt><dd>{status.books.toLocaleString()}</dd></div>
      <div><dt>Downloaded</dt><dd>{status.downloaded.toLocaleString()}</dd></div>
      <div><dt>Waiting to sync</dt><dd>{status.pending.toLocaleString()}</dd></div>
    </dl>
    <p className="t-body" role="status">
      <span className={status.state === 'online' ? styles.secondary : styles.accent}>{state}</span>
    </p>
    {status.error && status.state !== 'online' && <p className={`t-caption ${styles.secondary}`}>{status.error}</p>}
    {status.keychainError && <p className={styles.error}>{status.keychainError}</p>}
    <p className={`t-caption ${styles.tertiary}`}>
      This computer appears as “{account.deviceName}” in your devices on the server.
    </p>
    {error && <p className={styles.error} role="alert">{error}</p>}
    {confirming ? <div className={styles.serverActions}>
      <p className="t-body">
        {status.pending === 1 ? '1 change hasn’t' : `${status.pending} changes haven’t`} reached the server yet and will be lost. Sign out anyway?
      </p>
      <button type="button" className={styles.primaryButton} disabled={busy}
        onClick={() => { void run(signOut) }}>Sign out</button>
      <button type="button" className={styles.secondaryButton} onClick={() => setConfirming(false)}>Cancel</button>
    </div> : <div className={styles.serverActions}>
      <button type="button" className={styles.primaryButton} disabled={busy}
        onClick={() => { void run(syncNow) }}>{busy ? 'Syncing…' : 'Sync now'}</button>
      <button type="button" className={styles.secondaryButton} disabled={busy}
        onClick={() => { if (status.pending > 0) setConfirming(true); else void run(signOut) }}>Sign out</button>
    </div>}
    <p className={`t-caption ${styles.tertiary}`}>
      Signing out keeps downloaded books and your reading on this computer.
    </p>
  </div>
}
