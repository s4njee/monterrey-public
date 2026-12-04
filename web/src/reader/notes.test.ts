import { describe, expect, it } from 'vitest'
import type { Chapter } from '../api'
import { groupNotes, notesMarkdown, type NoteRecord } from './notes'

const at = new Date(2026, 10, 23, 12).getTime()
const note = (id: string, position: number, quote: string, extra: Partial<NoteRecord['value']> = {}): NoteRecord =>
  ({ id, updatedAt: at, value: { locator: { locations: { position }, text: { highlight: quote } }, color: 'paper', ...extra } })
const chapters = [
  { title: 'Book I', href: 'b1.xhtml', level: 0, startPosition: 1, pages: 50, state: 'unread' },
  { title: 'Book II', href: 'b2.xhtml', level: 0, startPosition: 51, pages: 50, state: 'unread' },
] as Chapter[]
const records = [
  note('c', 70, 'a later passage', { color: 'rose' }),
  note('a', 10, 'Miss Brooke had that kind of beauty', { note: 'Opening line' }),
  note('b', 20, 'a second passage'),
  note('d', 30, 'gone', { deleted: true }),
]

describe('notes', () => {
  it('groups by chapter in reading order and filters', () => {
    const groups = groupNotes(records, chapters, 100)
    expect(groups.map((g) => g.chapter)).toEqual(['Book I', 'Book II'])
    expect(groups[0].notes.map((n) => n.record.id)).toEqual(['a', 'b'])
    expect(groupNotes(records, chapters, 100, 'BEAUTY')[0].notes[0].record.id).toBe('a')
    expect(groupNotes(records, chapters, 100, '', 'rose')[0].chapter).toBe('Book II')
  })

  it('exports the same Markdown as the app', () => {
    const md = notesMarkdown('Middlemarch', ['George Eliot'], records, chapters, 100)
    expect(md.startsWith('# Middlemarch\n\n*George Eliot*\n')).toBe(true)
    expect(md).toContain('## Book I\n\n> Miss Brooke had that kind of beauty\n\nOpening line\n')
    expect(md).toContain('<sub>Page 70 · rose · 2026-11-23</sub>')
    expect(md).not.toContain('gone')
  })
})
