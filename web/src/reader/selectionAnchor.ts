import { Locator } from '@readium/shared'

const contextLength = 100

// The navigator supplies the publication href and the selected string. Capture
// the surrounding text from the same-origin EPUB frame before focus moves to
// the toolbar, so a different renderer can resolve the same quote.
export function selectionAnchor(locator: Locator, text: string, host: HTMLElement | null) {
  const serialized = locator.serialize() as {
    text?: Record<string, unknown>
  }
  for (const frame of host?.querySelectorAll('iframe') ?? []) {
    const doc = frame.contentDocument
    const selection = doc?.getSelection()
    if (!doc?.body || !selection?.rangeCount || selection.toString().trim() !== text.trim()) continue
    const range = selection.getRangeAt(0)
    const preceding = doc.createRange()
    preceding.selectNodeContents(doc.body)
    preceding.setEnd(range.startContainer, range.startOffset)
    const following = doc.createRange()
    following.selectNodeContents(doc.body)
    following.setStart(range.endContainer, range.endOffset)
    return Locator.deserialize({
      ...serialized,
      text: {
        before: preceding.toString().slice(-contextLength),
        highlight: selection.toString(),
        after: following.toString().slice(0, contextLength),
      },
    })
  }
  return Locator.deserialize({
    ...serialized,
    text: { ...serialized.text, highlight: serialized.text?.highlight ?? text },
  })
}
