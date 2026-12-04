import { useEffect, useId, useRef, type ReactNode } from 'react'
import styles from './reader.module.css'

/** A modal panel. `preview` docks it at the bottom over a clear backdrop, so
 *  changes (e.g. reading settings) can be seen live on the page behind it. */
export function ReaderDialog({ title, children, close, preview }: { title: string; children: ReactNode; close: () => void; preview?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null)
  const id = useId()
  useEffect(() => {
    const dialog = ref.current
    if (dialog && !dialog.open) dialog.showModal()
    return () => { if (dialog?.open) dialog.close() }
  }, [])
  return <dialog ref={ref} className={`${styles.dialog} ${preview ? styles.previewDialog : ''}`} aria-labelledby={id} onCancel={(event) => {
    event.preventDefault()
    close()
  }}>
    <div className={styles.dialogHeader}>
      <h2 id={id} className="t-section-title">{title}</h2>
      <button type="button" className={styles.control} aria-label="Close dialog" onClick={close}>×</button>
    </div>
    {children}
  </dialog>
}
