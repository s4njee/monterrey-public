// Grouping and Markdown export for notes. The Markdown matches
// app/lib/data/notes_export.dart.
import type { Chapter } from '../api'

export type NoteRecord = {
  id: string
  updatedAt: number
  value: {
    locator?: unknown
    color?: string
    note?: string
    deleted?: boolean
  }
}

export const colorNames: Record<string, string> = { paper: 'Paper', rose: 'Rose', sage: 'Sage', lavender: 'Lavender' }

type LocatorShape = { locations?: { position?: number; totalProgression?: number }; text?: { highlight?: string } }
export type NoteEntry = { record: NoteRecord; position: number; quote: string; note: string; color: string }

export function groupNotes(records: NoteRecord[], chapters: Chapter[], pageCount: number, query = '', color?: string) {
  const q = query.trim().toLowerCase()
  const entries: NoteEntry[] = []
  for (const record of records) {
    if (record.value.deleted) continue
    const locator = record.value.locator as LocatorShape | undefined
    const loc = locator?.locations
    const position = loc?.position ?? Math.round((loc?.totalProgression ?? 0) * pageCount)
    const entry = {
      record, position,
      quote: locator?.text?.highlight ?? '',
      note: (record.value.note ?? '').trim(),
      color: record.value.color ?? 'paper',
    }
    if (color && entry.color !== color) continue
    if (q && !entry.quote.toLowerCase().includes(q) && !entry.note.toLowerCase().includes(q)) continue
    entries.push(entry)
  }
  entries.sort((a, b) => a.position - b.position)
  const groups: { chapter: string; notes: NoteEntry[] }[] = []
  for (const e of entries) {
    const chapter = chapters.filter((c) => c.pages > 0 && c.startPosition <= e.position).at(-1)?.title ?? ''
    if (groups.at(-1)?.chapter !== chapter) groups.push({ chapter, notes: [] })
    groups.at(-1)!.notes.push(e)
  }
  return groups
}

const isoDate = (ms: number) => {
  const d = new Date(ms)
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

export function notesMarkdown(title: string, authors: string[], records: NoteRecord[], chapters: Chapter[], pageCount: number) {
  let out = `# ${title}\n`
  if (authors.length) out += `\n*${authors.join(', ')}*\n`
  const groups = groupNotes(records, chapters, pageCount)
  if (!groups.length) out += '\nNo notes or highlights yet.\n'
  for (const { chapter, notes } of groups) {
    out += `\n## ${chapter || 'Notes'}\n`
    for (const n of notes) {
      out += '\n' + n.quote.trim().split('\n').map((line) => `> ${line}\n`).join('')
      if (n.note) out += `\n${n.note}\n`
      out += `\n<sub>Page ${n.position} · ${n.color} · ${isoDate(n.record.updatedAt)}</sub>\n`
    }
  }
  return out
}

