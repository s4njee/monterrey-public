import { useState } from 'react'
import styles from './BookCover.module.css'

import { placeholderColors } from './placeholderColors'

type Size = 'grid' | 'card' | 'hero'

export function BookCover({
  title,
  author,
  src,
  size = 'grid',
}: {
  title: string
  author?: string
  src?: string
  size?: Size
}) {
  const [failedSource, setFailedSource] = useState<string>()
  const [bg, fg] = placeholderColors(title)
  return (
    <div
      className={`${styles.cover} ${styles[size]}`}
      style={{ background: bg, color: fg }}
      role="img"
      aria-label={author ? `Cover of ${title} by ${author}` : `Cover of ${title}`}
    >
      {src && failedSource !== src ? (
        <img className={styles.art} src={src} alt="" loading={size === 'grid' ? 'lazy' : 'eager'}
          onError={() => setFailedSource(src)} />
      ) : (
        <>
          <div className={styles.title}>{title}</div>
          {author && (
            <div>
              {size === 'hero' && <div className={styles.rule} />}
              <div className={styles.author}>{author}</div>
            </div>
          )}
        </>
      )}
    </div>
  )
}
