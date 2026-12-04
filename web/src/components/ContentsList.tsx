import { useState, type ReactNode } from 'react'
import type { Chapter } from '../api'
import styles from './ContentsList.module.css'

type Branch = { chapter: Chapter; children: Branch[] }

function nest(chapters: Chapter[]) {
  const root: Branch[] = []
  const stack: Branch[] = []
  for (const chapter of chapters) {
    while (stack.length && stack[stack.length - 1].chapter.level >= chapter.level) stack.pop()
    const branch = { chapter, children: [] }
    const parent = stack[stack.length - 1]
    ;(parent?.children ?? root).push(branch)
    stack.push(branch)
  }
  return root
}

function ContentsBranch({ branch, render, current }: { branch: Branch; render: RenderChapter; current?: Chapter }) {
  const { chapter, children } = branch
  const [expanded, setExpanded] = useState(false)
  const active = current ? current === chapter : chapter.state === 'current'
  const caption = active ? 'Current' : chapter.state === 'read' ? 'Read' :
    chapter.pages > 0 ? `${chapter.pages} pp.` : ''
  return (
    <li>
      <div className={styles.row} data-active={active || undefined}>
        {render(chapter)}
        {caption && <span className={styles.caption}>{caption}</span>}
        {children.length > 0 && <button
          type="button" className={styles.expand}
          aria-label={`${expanded ? 'Collapse' : 'Expand'} ${chapter.title}`}
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >{expanded ? '−' : '+'}</button>}
      </div>
      {expanded && <ul className={styles.children}>
        {children.map((child, index) => <ContentsBranch key={index} branch={child} render={render} current={current} />)}
      </ul>}
    </li>
  )
}

type RenderChapter = (chapter: Chapter) => ReactNode

export function ContentsList({ chapters, render, page }: { chapters: Chapter[]; render: RenderChapter; page?: number }) {
  const current = page ? chapters.findLast((chapter) => chapter.startPosition > 0 && chapter.startPosition <= page) : undefined
  return <ul className={styles.list}>
    {nest(chapters).map((branch, index) => <ContentsBranch key={index} branch={branch} render={render} current={current} />)}
  </ul>
}
