import type { ScheduledTrip } from '../api/types'

const local = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23', timeZoneName: 'longOffset' })

export default function DepartureBoard({ trips, stopId }: { trips: ScheduledTrip[]; stopId: string }) {
  const rows = new Map<string, { date: string; hour: string; offset: string; localHour: string; firstAt: number; departures: { id: string; at: string; minute: string; full: string; derived: boolean }[] }>()
  for (const trip of trips) for (const stop of trip.stop_times.filter((item) => item.stop_id === stopId)) {
    const parts = Object.fromEntries(local.formatToParts(new Date(stop.expected_at)).map((part) => [part.type, part.value]))
    const date = `${parts.day}/${parts.month}/${parts.year}`
    const localHour = `${date} ${parts.hour}`
    const offset = parts.timeZoneName.replace('GMT', 'UTC').replace('+00:00', '')
    const key = `${localHour} ${offset}`
    const at = Date.parse(stop.expected_at)
    const row = rows.get(key) ?? { date, hour: parts.hour, offset, localHour, firstAt: at, departures: [] }
    row.firstAt = Math.min(row.firstAt, at)
    rows.set(key, row)
    row.departures.push({ id: `${trip.dated_trip_id}-${stop.position}`, at: stop.expected_at,
      minute: parts.minute, full: `${date} ${parts.hour}:${parts.minute}:${parts.second} ${offset}`, derived: trip.timetable_kind === 'derived' })
  }
  const orderedRows = [...rows.entries()].sort(([, a], [, b]) => a.firstAt - b.firstAt)
  const seenHours = new Set<string>()
  const repeatedHours = new Set<string>()
  for (const [, row] of orderedRows) {
    if (seenHours.has(row.localHour)) repeatedHours.add(row.localHour)
    seenHours.add(row.localHour)
  }
  return <table className="departure-board" aria-label="Horário de saídas">
    <caption>Saídas previstas · Europe/Lisbon</caption>
    <thead><tr><th scope="col">Hora</th><th scope="col">Minutos</th></tr></thead>
    <tbody>{orderedRows.map(([key, row], index, entries) =>
      <tr key={key}><th scope="row">{(index === 0 || entries[index - 1][1].date !== row.date) && <small>{row.date}</small>}{row.hour}{repeatedHours.has(row.localHour) && <small>{row.offset}</small>}</th>
        <td><div className="departure-minutes">{row.departures.sort((a, b) => Date.parse(a.at) - Date.parse(b.at)).map((departure) =>
          <time key={departure.id} dateTime={departure.at} title={`${departure.full} · ${departure.derived ? 'Derivado para demonstração' : 'Oficial'}`}
            aria-label={`Saída ${departure.full}${departure.derived ? ', horário derivado' : ''}`}>{departure.minute}{departure.derived && <sup>*</sup>}</time>)}</div></td></tr>)}</tbody>
  </table>
}
