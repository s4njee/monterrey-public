import { InvalidPDFException, PasswordException, PDFWorker, type PDFDocumentProxy } from 'pdfjs-dist'
import { bookPath } from '../api'
import { openPdfDocument, type LocalPdfFile } from './pdfDocument'

export type PdfJob = LocalPdfFile & { id: string; token: number }

export function pdfInspector() {
  const worker = PDFWorker.create({})
  return {
    async inspect(job: PdfJob, signal: AbortSignal) {
      try {
        const { doc, close, interrupted } = await openPdfDocument(`${bookPath(job.id)}/file`, signal, { local: job, worker })
        try {
          return await Promise.race([inspectPages(doc, signal), interrupted])
        } finally {
          await close()
        }
      } catch (error) {
        if (signal.aborted) throw error
        const message = error instanceof PasswordException
          ? 'This PDF is password-protected. Open an unlocked copy to read it here.'
          : error instanceof InvalidPDFException
            ? 'This PDF is damaged or has no readable pages. Open a complete copy of the file.'
            : error instanceof Error ? error.message : 'This PDF could not be read. Open a complete copy of the file.'
        return { status: 'failed', message }
      }
    },
    close: () => worker.destroy(),
  }
}

async function inspectPages(doc: PDFDocumentProxy, signal: AbortSignal) {
  if (!doc.numPages) throw new Error('This PDF has no pages. Open a complete copy of the file.')
  const metadata = await doc.getMetadata().catch(() => undefined)
  const pages = []
  for (let number = 1; number <= doc.numPages; number++) {
    signal.throwIfAborted()
    const page = await doc.getPage(number)
    const { width, height } = page.getViewport({ scale: 1 })
    if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0 ||
      width > 0xffffffff || height > 0xffffffff) {
      throw new Error(`Page ${number} has invalid dimensions. Open a valid copy of the PDF.`)
    }
    pages.push({ width: Math.max(1, Math.round(width)), height: Math.max(1, Math.round(height)) })
  }
  const title = (metadata?.info as { Title?: unknown } | undefined)?.Title
  return { status: 'ready', title: typeof title === 'string' ? title : undefined, pages }
}
