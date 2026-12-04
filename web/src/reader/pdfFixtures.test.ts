/// <reference types="node" />

import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { getDocument, InvalidPDFException, PasswordException } from 'pdfjs-dist/legacy/build/pdf.mjs'
import { describe, expect, it } from 'vitest'

const fixtures = new URL('../../../desktop/core/tests/fixtures/', import.meta.url)
const locked = new URL('../../../desktop/spike/pdf/testdata/locked.pdf', import.meta.url)

function fixture(name: string) {
  return new Uint8Array(readFileSync(new URL(name, fixtures)))
}

describe('desktop PDF fixtures', () => {
  it('exposes selectable text and a nested outline in the field guide', async () => {
    const standardFontDataUrl = fileURLToPath(new URL('../../node_modules/pdfjs-dist/standard_fonts/', import.meta.url))
    const task = getDocument({ data: fixture('field-guide.pdf'), standardFontDataUrl })
    try {
      const document = await task.promise
      expect(document.numPages).toBe(12)
      expect((await document.getOutline())?.[1].items[0].title).toBe('Chapter 1: Hedgerows')
      const contents = await (await document.getPage(1)).getTextContent()
      expect(contents.items).toContainEqual(expect.objectContaining({ str: 'A Small Field Guide' }))
    } finally {
      await task.destroy()
    }
  })

  it('exposes a rotated, cropped image-only page with effective dimensions', async () => {
    const task = getDocument({ data: fixture('rotated-scan.pdf') })
    try {
      const document = await task.promise
      expect(document.numPages).toBe(2)
      const page = await document.getPage(2)
      const viewport = page.getViewport({ scale: 1 })
      expect([page.rotate, viewport.width, viewport.height]).toEqual([90, 960, 800])
      expect((await page.getTextContent()).items).toEqual([])
    } finally {
      await task.destroy()
    }
  })

  it('requires the fixture password to open the locked document', async () => {
    const data = () => new Uint8Array(readFileSync(locked))
    const lockedTask = getDocument({ data: data() })
    try {
      await expect(lockedTask.promise).rejects.toBeInstanceOf(PasswordException)
    } finally {
      await lockedTask.destroy()
    }
    const unlockedTask = getDocument({ data: data(), password: 'fixture' })
    try {
      expect((await unlockedTask.promise).numPages).toBe(1)
    } finally {
      await unlockedTask.destroy()
    }
  })

  it('rejects a truncated PDF even when the file header is intact', async () => {
    const task = getDocument({ data: fixture('field-guide.pdf').slice(0, 24) })
    try {
      await expect(task.promise).rejects.toBeInstanceOf(InvalidPDFException)
    } finally {
      await task.destroy()
    }
  })
})
