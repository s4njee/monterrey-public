// Reading settings ("Aa"), shown as a sidebar on wide windows and a bottom sheet
// otherwise (backlog R1). Order, most used first: text size, font, margins,
// page colour, page turns, Customize, Reset.
import type { CSSProperties, ReactNode } from 'react'
import { fonts, kelvin, margins, pagePalette, pageThemes, textSizes, type MarginChoice, type ReadingSettings } from './readingSettings'
import styles from './reader.module.css'

/** A page with lines: wider lines for narrower margins. */
function MarginIcon({ choice }: { choice: MarginChoice }) {
  const inset = { narrow: 3, normal: 6, wide: 9 }[choice]
  return <svg viewBox="0 0 28 34" width="28" height="34" aria-hidden="true">
    <rect x="0.5" y="0.5" width="27" height="33" rx="3" fill="none" stroke="currentColor" opacity="0.5" />
    {[8, 13, 18, 23].map((y) => <line key={y} x1={inset} x2={28 - inset} y1={y} y2={y} stroke="currentColor" strokeWidth="2" strokeLinecap="round" />)}
  </svg>
}

export function ReadingSettingsPanel({ settings: s, update, reset, isDefault, appDark, children, type = true }: {
  settings: ReadingSettings
  update: (change: Partial<ReadingSettings>) => void
  /** Back to the defaults (R1.4); omitted where there's nothing to reset. */
  reset?: () => void
  isDefault?: boolean
  appDark: boolean
  /** Format-specific options (e.g. comic layout), shown after the page colours. */
  children?: ReactNode
  /** False for comics: no type, size or text layout options. */
  type?: boolean
}) {
  const size = s.textSize + 1
  return <div className={styles.settingsPanel}>
    {type && <>
      <div className={styles.sizeStepper} role="group" aria-label={`Text size, ${size} of ${textSizes}`}>
        <button type="button" aria-label="Smaller text" disabled={s.textSize === 0}
          onClick={() => update({ textSize: s.textSize - 1 })} style={{ fontSize: 15 }}>A</button>
        <span className={styles.dots} aria-hidden="true">
          {Array.from({ length: textSizes }, (_, i) => <span key={i} data-on={i <= s.textSize || undefined} />)}
        </span>
        <button type="button" aria-label="Larger text" disabled={s.textSize === textSizes - 1}
          onClick={() => update({ textSize: s.textSize + 1 })} style={{ fontSize: 24 }}>A</button>
      </div>

      <div className={styles.fontList} role="radiogroup" aria-label="Font">
        {fonts.map((f) => <button key={f.id} type="button" role="radio" aria-checked={s.font === f.id}
          style={{ fontFamily: f.family } as CSSProperties} onClick={() => update({ font: f.id })}>
          {f.label}
        </button>)}
      </div>

      <div className={styles.marginChoices} role="radiogroup" aria-label="Margins">
        {margins.map((m) => <button key={m.id} type="button" role="radio" aria-checked={s.margins === m.id}
          onClick={() => update({ margins: m.id })}>
          <MarginIcon choice={m.id} />
          <span>{m.label}</span>
        </button>)}
      </div>
    </>}

    <div className={styles.swatches} role="radiogroup" aria-label="Page colour">
      {pageThemes.map((t) => {
        const palette = pagePalette(t.id, appDark)
        return <button key={t.id} type="button" role="radio" aria-checked={s.pageTheme === t.id}
          className={styles.swatch} onClick={() => update({ pageTheme: t.id })}
          title={t.id === 'auto' ? 'Follows the app’s light or dark theme' : undefined}>
          <span className={`${styles.swatchFace} ${t.id === 'auto' ? styles.swatchAuto : ''}`}
            style={t.id === 'auto' ? undefined : { background: palette.bg, color: palette.ink }}>Aa</span>
          <span className={styles.swatchLabel}>{t.label}</span>
        </button>
      })}
    </div>

    <label className={styles.warmth}>
      <span className={styles.rowLabel}><span>Warmth</span><span>{s.warmth === 0 ? 'Off' : `${kelvin(s.warmth)}K`}</span></span>
      <input type="range" min={0} max={1} step={0.05} value={s.warmth}
        aria-valuetext={s.warmth === 0 ? 'Off' : `${kelvin(s.warmth)} Kelvin`}
        onChange={(e) => update({ warmth: Number(e.target.value) })} />
    </label>

    {children}

    {type && <>
      <div className={styles.segmented} role="radiogroup" aria-label="Layout">
        {(['paged', 'scroll'] as const).map((layout) => <button key={layout} type="button" role="radio"
          aria-checked={s.layout === layout} onClick={() => update({ layout })}>
          {layout === 'paged' ? 'Page turns' : 'Scroll'}
        </button>)}
      </div>

      <details className={styles.more}>
        <summary>Customize</summary>
        <label className={styles.option}>Line spacing <span>{s.lineHeight.toFixed(1)}</span>
          <input type="range" min={1.2} max={2.2} step={0.1} value={s.lineHeight}
            onChange={(e) => update({ lineHeight: Number(e.target.value) })} />
        </label>
        <label className={styles.check}><input type="checkbox" checked={s.justify}
          onChange={(e) => update({ justify: e.target.checked })} /> Justify text</label>
        <label className={styles.check}><input type="checkbox" checked={s.hyphens}
          onChange={(e) => update({ hyphens: e.target.checked })} /> Hyphenation</label>
      </details>
    </>}

    {reset && <button type="button" className={styles.resetButton} disabled={isDefault} onClick={reset}>
      Reset to defaults
    </button>}
  </div>
}
