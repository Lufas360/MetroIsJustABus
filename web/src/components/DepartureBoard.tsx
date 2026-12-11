import type { Disruption } from '../api/disruptions'
import type { ScheduledTrip } from '../api/types'

const local = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', timeZoneName: 'longOffset', hourCycle: 'h23' })

export default function DepartureBoard({ trips, stopId, alerts }: { trips: ScheduledTrip[]; stopId: string; alerts?: Map<string, Disruption[]> }) {
  const offsets = new Map<string, Set<string>>()
  const rows = new Map<string, { date: string; hour: string; civilHour: string; offset: string; first: number; departures: { id: string; at: string; minute: string; full: string; derived: boolean; alertLabel: string }[] }>()
  for (const trip of trips) for (const stop of trip.stop_times.filter((item) => item.stop_id === stopId)) {
    const parts = Object.fromEntries(local.formatToParts(new Date(stop.expected_at)).map((part) => [part.type, part.value]))
    const date = `${parts.day}/${parts.month}/${parts.year}`
    const civilHour = `${parts.year}-${parts.month}-${parts.day} ${parts.hour}`
    const offset = parts.timeZoneName === 'GMT' ? 'UTC+00:00' : parts.timeZoneName.replace('GMT', 'UTC')
    const key = `${civilHour} ${offset}`
    const at = Date.parse(stop.expected_at)
    const row = rows.get(key) ?? { date, hour: parts.hour, civilHour, offset, first: at, departures: [] }
    row.first = Math.min(row.first, at)
    rows.set(key, row)
    const seen = offsets.get(civilHour) ?? new Set<string>()
    seen.add(offset)
    offsets.set(civilHour, seen)
    row.departures.push({ id: `${trip.dated_trip_id}-${stop.position}`, at: stop.expected_at,
      minute: parts.minute + (parts.second === '00' ? '' : `:${parts.second}`), full: `${date} ${parts.hour}:${parts.minute}:${parts.second}`, derived: trip.timetable_kind === 'derived',
      alertLabel: (alerts?.get(trip.dated_trip_id) ?? []).map(alert => alert.kind === 'cancellation' ? 'Cancelada' : 'Desvio').join(', ') })
  }
  return <table className="departure-board" aria-label="Horário de saídas">
    <caption>Saídas previstas · Europe/Lisbon</caption>
    <thead><tr><th scope="col">Hora</th><th scope="col">Minutos</th></tr></thead>
    <tbody>{[...rows.entries()].sort(([, a], [, b]) => a.first - b.first).map(([key, row], index, entries) =>
      <tr key={key}><th scope="row">{(index === 0 || entries[index - 1][1].date !== row.date) && <small>{row.date}</small>}{row.hour}{(offsets.get(row.civilHour)?.size ?? 0) > 1 && ` ${row.offset}`}</th>
        <td><div className="departure-minutes">{row.departures.sort((a, b) => Date.parse(a.at) - Date.parse(b.at)).map((departure) =>
          <time key={departure.id} dateTime={departure.at} title={`${departure.full} · ${departure.derived ? 'Derivado para demonstração' : 'Oficial'}`}
            aria-label={`Saída ${departure.full} ${row.offset}${departure.derived ? ', horário derivado' : ''}${departure.alertLabel ? ', ' + departure.alertLabel : ''}`}>{departure.minute}{departure.alertLabel && ' · ' + departure.alertLabel}{departure.derived && <sup>*</sup>}</time>)}</div></td></tr>)}</tbody>
  </table>
}
