// NFR-11: staff choose and read dates in Europe/Lisbon, whatever the browser's time zone is.
const day = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })
const hour = new Intl.DateTimeFormat('en-GB', { timeZone: 'Europe/Lisbon', hour: '2-digit', hourCycle: 'h23' })
const full = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', dateStyle: 'short', timeStyle: 'medium' })

/** The Lisbon calendar day of an instant, as `YYYY-MM-DD`. */
export const lisbonDay = (instant: Date) => day.format(instant)

export const lisbonTime = (instant: string) => full.format(new Date(instant))

/** The instant a Lisbon day starts. Midnight is never repeated or skipped: clocks change at 01:00 UTC. */
export function lisbonDayStart(date: string): string {
  const utc = new Date(`${date}T00:00:00Z`)
  if (hour.format(utc) !== '00') utc.setTime(utc.getTime() - 3_600_000)
  return utc.toISOString()
}

export function addDays(date: string, days: number): string {
  const utc = new Date(`${date}T00:00:00Z`)
  utc.setUTCDate(utc.getUTCDate() + days)
  return utc.toISOString().slice(0, 10)
}
