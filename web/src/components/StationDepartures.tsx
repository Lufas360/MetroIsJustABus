import { useCallback, useEffect, useState } from 'react'
import { api } from '../api/client'
import type { StopSummary } from '../api/types'
import { useRequest } from '../api/useRequest'
import { scheduleHref } from '../pages/scheduleLinks'
import Failure from './RequestFailure'
import { repeatedLisbonOffset } from '../lisbonTime'

const serviceDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', dateStyle: 'short' })
const hour = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', timeStyle: 'short', hourCycle: 'h23' })
const dayLabel = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', day: 'numeric', month: 'short' })
const preference = 'metro.departures.stop'

function Departures({ stop, today, now }: { stop: StopSummary; today: string; now: number }) {
  const load = useCallback(async (signal: AbortSignal) => {
    // Trips after midnight can belong to yesterday's service date.
    const dates = [-1, 0, 1].map(offset =>
      new Date(Date.parse(today + 'T12:00:00Z') + offset * 86400000).toISOString().slice(0, 10))
    const [answers, lines] = await Promise.all([
      Promise.all(dates.map(date => api.stopTrips(stop.id, date, signal))),
      Promise.all(stop.lines.map(id => api.line(id, signal))),
    ])
    const rows = answers.flatMap(answer => answer.trips.flatMap(trip => {
      const line = lines.find(item => item.id === trip.line_id)
      const variant = line?.variants.find(item => item.id === trip.variant_id)
      const terminal = variant?.stops.reduce((last, item) => item.position > last.position ? item : last, variant.stops[0])
      if (!line || !terminal) return []
      return trip.stop_times.filter(item => item.stop_id === stop.id && item.position < terminal.position)
        .map(item => ({ at: Date.parse(item.expected_at), iso: item.expected_at, terminal: terminal.name,
          id: trip.dated_trip_id + ':' + item.position, code: line.code, color: line.color, demo: trip.timetable_kind === 'derived',
          mapHref: '/map?' + new URLSearchParams({ line: line.id }),
          href: scheduleHref({ lineId: line.id, variantId: trip.variant_id, stopId: stop.id, date: answer.service_date }) }))
    })).sort((a, b) => a.at - b.at || a.code.localeCompare(b.code))
    return { rows, missing: answers.slice(1).some(answer => answer.availability === 'no_timetable') }
  }, [stop, today])
  const { result, retry } = useRequest(load, 'Esta paragem já não está disponível.')
  if (result.state === 'loading') return <p role="status">A consultar o horário…</p>
  if (result.state === 'error') return <Failure message={result.message} retry={retry} />
  const upcoming = result.data.rows.filter(row => row.at >= now).slice(0, 3)
  return <>
    {result.data.missing && <p>Há datas sem horário publicado.</p>}
    {upcoming.length ? <ol className="station-times" aria-label="Próximas partidas programadas">{upcoming.map(row =>
      <li key={row.id}><time dateTime={row.iso}>{hour.format(row.at) + repeatedLisbonOffset(row.at)}
        {serviceDate.format(row.at) !== today && <small>{dayLabel.format(row.at)}</small>}</time>
        <a href={row.href} aria-label={`Ver horário de ${row.code} para ${row.terminal} às ${hour.format(row.at) + repeatedLisbonOffset(row.at)}`}><span className="departure-code" style={{ borderColor: row.color }}>{row.code}</span>
          <span>{row.terminal}{row.demo && <small>Horário de demonstração</small>}</span></a></li>)}</ol>
      : <p>Sem partidas programadas até ao fim do serviço de amanhã.</p>}
    {upcoming[0] && <a className="departure-map" href={upcoming[0].mapHref}>Ver {upcoming[0].code} no mapa →</a>}
  </>
}

export default function StationDepartures({ stops }: { stops: StopSummary[] }) {
  const [selected, setSelected] = useState(() => {
    try { return localStorage.getItem(preference) ?? '' } catch { return '' }
  })
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [])
  const stop = stops.find(item => item.id === selected)
  const today = serviceDate.format(now)
  return <div className="station-selection">
    <label htmlFor="departure-stop">Paragem de partida</label>
    <select id="departure-stop" value={stop?.id ?? ''} onChange={event => {
      const id = event.target.value
      setSelected(id)
      try { localStorage.setItem(preference, id) } catch { /* Selection also works without storage. */ }
    }}>
      <option value="">Escolhe a tua paragem</option>
      {stops.map(item => <option key={item.id} value={item.id}>{item.name} · {item.lines.join(' / ')}</option>)}
    </select>
    {stop && <Departures key={stop.id + today} stop={stop} today={today} now={now} />}
  </div>
}
