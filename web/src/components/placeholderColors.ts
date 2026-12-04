import { coverPalette } from '../styles/tokens'

/** Same FNV-1a hash as the Flutter BookCover, so a title gets the same colours everywhere. */
export function placeholderColors(title: string): [string, string] {
  let h = 0x811c9dc5
  for (const ch of title.toLowerCase()) {
    for (let i = 0; i < ch.length; i++) {
      h = Math.imul(h ^ ch.charCodeAt(i), 0x01000193) >>> 0
    }
  }
  return coverPalette[h % coverPalette.length] as [string, string]
}
