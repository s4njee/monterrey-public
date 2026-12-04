// GENERATED from design/tokens.json by tools/gen_tokens.dart. Do not edit.

/** Placeholder cover colours [background, foreground], picked by hashing the title. */
export const coverPalette: readonly (readonly [string, string])[] = [
  ['#C9A27A', '#3B2414'],
  ['#2F4A52', '#E8DCC4'],
  ['#7D8A5A', '#F3EAD6'],
  ['#8C2F2A', '#F5DCC8'],
  ['#E3CFA8', '#5A3520'],
  ['#4A3A5A', '#EFDCC8'],
  ['#3B2A1E', '#E8C99A'],
  ['#D78A4F', '#2E1A0E'],
  ['#6B3A2A', '#F2DCC0'],
]

/** Page palettes offered in the reading settings sheet. */
export const readerThemes = {
  paper: { label: 'Paper', bg: '#F5EEE1', ink: '#3B2A1E', isDark: false },
  sepia: { label: 'Sepia', bg: '#E6D2AE', ink: '#4A2F1C', isDark: false },
  dusk: { label: 'Dusk', bg: '#4A3A30', ink: '#E9D6B6', isDark: true },
  night: { label: 'Night', bg: '#110C09', ink: '#ECDCC0', isDark: true },
} as const

export type ReaderThemeName = keyof typeof readerThemes
