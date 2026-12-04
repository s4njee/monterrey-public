import styles from './reader.module.css'

export function ResumeNotice({ offer, jump, stay }: {
  offer: { locator: { locations?: { position?: number } }; deviceName?: string }
  jump: () => void
  stay: () => void
}) {
  const page = offer.locator.locations?.position
  const device = offer.deviceName || 'another device'
  return <>
    <p>{page ? `Continue from page ${page} on ${device}?` : `Continue from ${device}?`}</p>
    <div className={styles.noticeActions}>
      <button type="button" className={styles.control} onClick={jump}>Jump</button>
      <button type="button" className={styles.control} onClick={stay}>Stay</button>
    </div>
  </>
}
