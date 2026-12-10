const lisbonClock = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
})
const lisbonOffset = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Europe/Lisbon', timeZoneName: 'longOffset',
})

// An instant in the autumn overlap has the same civil clock time one hour away.
export function repeatedLisbonOffset(instant: number): string {
  const civil = lisbonClock.format(instant)
  if (lisbonClock.format(instant - 3600000) !== civil && lisbonClock.format(instant + 3600000) !== civil) return ''
  const offset = lisbonOffset.formatToParts(instant).find(part => part.type === 'timeZoneName')?.value
  if (!offset) return ''
  return offset === 'GMT' ? ' UTC+00:00' : ' ' + offset.replace('GMT', 'UTC')
}

export function lisbonYear(now = new Date()): string {
  return lisbonClock.formatToParts(now).find(part => part.type === 'year')!.value
}

// The browser's own time zone is irrelevant. Match the requested civil time
// against the offsets Lisbon uses around that date, rejecting gaps and overlaps.
export function lisbonCivilTimestamp(value: string, year: string): string | null {
  const match = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{4}))?\s+(\d{1,2}):(\d{2})$/.exec(value)
  if (!match) return null
  const [, day, month, chosenYear = year, hours, minutes] = match
  const date = chosenYear + '-' + month.padStart(2, '0') + '-' + day.padStart(2, '0')
  const time = hours.padStart(2, '0') + ':' + minutes
  const wall = date + 'T' + time + ':00'
  const nominal = Date.parse(wall + 'Z')
  if (!Number.isFinite(nominal) || new Date(nominal).toISOString().slice(0, 19) !== wall) return null
  const offsets = new Set([nominal - 86400000, nominal + 86400000].map(instant =>
    lisbonOffset.formatToParts(instant).find(part => part.type === 'timeZoneName')?.value ?? 'GMT'))
  const matches = [...offsets].map(offset => wall + (offset === 'GMT' || offset === 'GMT+00:00' ? 'Z' : offset.slice(3)))
    .filter(timestamp => lisbonClock.format(Date.parse(timestamp)) === date + ' ' + time)
  return matches.length === 1 ? matches[0] : null
}
