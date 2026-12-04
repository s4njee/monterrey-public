export type ThemeChoice = 'system' | 'paper' | 'paper-night'

const KEY = 'monterrey.theme'

/** Reads the saved theme choice; storage can be unavailable (private mode), so fall back to system. */
export function loadTheme(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY)
    if (v === 'paper' || v === 'paper-night' || v === 'system') return v
  } catch {
    /* storage unavailable */
  }
  return 'system'
}

/** Applies a theme: an explicit choice sets data-theme; "system" removes it so tokens.css follows the OS. */
export function applyTheme(choice: ThemeChoice) {
  const root = document.documentElement
  if (choice === 'system') root.removeAttribute('data-theme')
  else root.setAttribute('data-theme', choice)
  try {
    localStorage.setItem(KEY, choice)
  } catch {
    /* storage unavailable */
  }
}
