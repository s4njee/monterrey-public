import type { BookDetail, ReadingLocator } from '../api'
import type { ThemeChoice } from '../theme'
import type { BrowserProgress, Resume } from './progress'
import type { ReadingSettings } from './readingSettings'

export type ReaderStart = { chapter?: string; page?: number; restart: boolean; notes: boolean }

export type BookReaderView = {
  book: BookDetail
  start: ReaderStart
  back: string
  progress: BrowserProgress
  initial?: ReadingLocator
  offer?: Resume['offer']
  resolve: (jumped: boolean) => void
  theme: ThemeChoice
  setTheme: (theme: ThemeChoice) => void
  /** Synced reading settings (page theme, warmth, type, layout). */
  reading: ReadingSettings
  setReading: (change: Partial<ReadingSettings>) => void
  /** Back to the default settings (backlog R1.4). */
  resetReading: () => void
  /** Whether every setting follows the defaults (nothing to reset). */
  readingIsDefault: boolean
  /** Whether the app is showing its dark theme (decides Auto pages). */
  appDark: boolean
}
