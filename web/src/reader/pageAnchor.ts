import { Locator } from '@readium/shared'

const highlightLength = 40
const contextLength = 60

/**
 * A locator for the first words on the visible page, with the text around them.
 * ts-toolkit goes to `text.highlight` when a locator has one, so this returns to
 * the same sentence after a reflow (backlog R3.3); its own locators only carry a
 * progression through the chapter, which can land a page away.
 */
export function pageAnchor(locator: Locator, host: HTMLElement | null): Locator | undefined {
  for (const frame of host?.querySelectorAll('iframe') ?? []) {
    const doc = frame.contentDocument
    const win = frame.contentWindow
    if (frame.style.visibility === 'hidden' || !doc?.body || !win) continue
    const inView = (r: DOMRect | undefined) => !!r && r.width > 0 &&
      r.left >= 0 && r.right <= win.innerWidth && r.top >= 0 && r.bottom <= win.innerHeight
    const overlaps = (r: DOMRect) => r.right > 0 && r.left < win.innerWidth && r.bottom > 0 && r.top < win.innerHeight
    const range = doc.createRange()
    const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT)
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = node.textContent ?? ''
      if (!text.trim()) continue
      range.selectNodeContents(node)
      if (!overlaps(range.getBoundingClientRect())) continue
      for (let i = 0; i < text.length; i++) {
        // Start at a word, so the highlight reads naturally and matches reliably.
        if (/\s/.test(text[i]) || (i > 0 && !/\s/.test(text[i - 1]))) continue
        range.setStart(node, i)
        range.setEnd(node, i + 1)
        if (!inView(range.getClientRects()[0])) continue
        const highlight = text.slice(i, i + highlightLength)
        if (highlight.trim().length < 8) break
        const before = doc.createRange()
        before.selectNodeContents(doc.body)
        before.setEnd(node, i)
        const after = doc.createRange()
        after.selectNodeContents(doc.body)
        after.setStart(node, Math.min(text.length, i + highlight.length))
        return Locator.deserialize({
          ...(locator.serialize() as object),
          text: {
            before: before.toString().slice(-contextLength),
            highlight,
            after: after.toString().slice(0, contextLength),
          },
        }) ?? undefined
      }
    }
  }
  return undefined
}
