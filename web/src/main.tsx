import { lazy, StrictMode, Suspense } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'

// Spike route (S0.3.2): the Readium reader against the Go server's RWPM harness.
const Root = location.pathname.startsWith('/spike/reader') ? lazy(() => import('./reader/EpubReader.tsx')) : App

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Suspense fallback={<p role="status">Opening reader…</p>}><Root /></Suspense>
  </StrictMode>,
)
