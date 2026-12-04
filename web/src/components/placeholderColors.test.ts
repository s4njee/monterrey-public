import { describe, expect, it } from 'vitest'
import { coverPalette } from '../styles/tokens'
import { placeholderColors } from './placeholderColors'

describe('placeholderColors', () => {
  it('matches the Flutter app (app/test/theme_test.dart)', () => {
    const expected: [string, number][] = [
      ['Middlemarch', 6],
      ['Moby-Dick', 5],
      ['My Ántonia', 8],
      ['Bleak House', 0],
    ]
    for (const [title, index] of expected) {
      expect(placeholderColors(title), title).toEqual(coverPalette[index])
    }
  })

  it('ignores case', () => {
    expect(placeholderColors('MIDDLEMARCH')).toEqual(placeholderColors('middlemarch'))
  })
})
