import { useDisruptions } from '../api/disruptions'
import { journeyAlerts } from '../pages/disruptionApplicability'
import DisruptionNotices from './DisruptionNotices'
import DepartureBoard from './DepartureBoard'
import { useCallback, useEffect, useState } from 'react'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import type { LineVariant } from '../api/types'
import Failure from './RequestFailure'
import { repeatedLisbonOffset } from '../lisbonTime'

const lisbonDateTime = new Intl.DateTimeFormat('pt-PT', {
  timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
})

export default function StopSchedule({ stopId, lineId, variantId, date, variants, station, showDisruptions = false }: {
  stopId: string; lineId?: string; variantId?: string; date: string; variants: LineVariant[]; station: string; showDisruptions?: boolean
}) {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 10000)
    return () => clearInterval(timer)
  }, [])
  const load = useCallback((signal: AbortSignal) => api.stopTrips(stopId, date, signal), [stopId, date])
  const { result, retry } = useRequest(load, 'A paragem selecionada não foi encontrada.')
  const disruptions = useDisruptions(showDisruptions)
  const needsFullTrips = showDisruptions && Boolean(lineId) && disruptions.items.some(item =>
    item.kind === 'cancellation' || item.kind === 'diversion')
  const loadFull = useCallback((signal: AbortSignal) =>
    needsFullTrips && lineId ? api.lineTrips(lineId, date, signal) : Promise.resolve(null),
  [needsFullTrips, lineId, date])
  const full = useRequest(loadFull)
  if (result.state === 'loading') return <p role="status">A carregar horários…</p>
  if (result.state === 'error') return <Failure message={result.message} retry={retry} />
  const { data } = result
  const trips = data.trips.filter((trip) => (!lineId || trip.line_id === lineId) && (!variantId || trip.variant_id === variantId))
  // By-stop responses may expose only the requested stop, so use variant positions.
  const terminals = new Map(variants.map(variant => [
    variant.id, variant.stops.reduce((last, stop) => stop.position > last.position ? stop : last, variant.stops[0]),
  ]))
  const alerts = new Map(
    (needsFullTrips && full.result.state === 'ready' ? full.result.data?.trips ?? [] : [])
      .map(trip => [trip.dated_trip_id, journeyAlerts(disruptions.items, trip)]),
  )
  const next = trips.flatMap(trip => {
    if (alerts.get(trip.dated_trip_id)?.some(alert => alert.kind === 'cancellation')) return []
    const terminal = terminals.get(trip.variant_id)
    return trip.stop_times.filter(stop => stop.stop_id === stopId && Date.parse(stop.expected_at) >= now
      && (!terminal || stop.position < terminal.position)).map(stop => ({ trip, stop }))
  }).sort((a, b) => Date.parse(a.stop.expected_at) - Date.parse(b.stop.expected_at)).slice(0, 3)
  const dayType = { working_day: 'Dia útil', saturday: 'Sábado', sunday_holiday: 'Domingo ou feriado' }[data.day_type]
  return <>
    {(disruptions.stale || (needsFullTrips && full.result.state === 'error')) && <p role="status">Os avisos de serviço podem estar desatualizados.</p>}
    <p>{dayType} · Data de serviço: {data.service_date}</p>
    {data.timetable && <p>{data.timetable.kind === 'derived' ? 'Horário derivado para demonstração' : 'Horário oficial'} · Válido desde {data.timetable.valid_from}</p>}
    {data.availability === 'no_timetable' ? <p>Não existe horário aplicável à data selecionada.</p>
      : data.availability === 'no_service' || trips.length === 0 ? <p>Não há viagens neste percurso e paragem para a data selecionada.</p>
        : <><section className="next-board"><h3>Próximas partidas · {station}</h3>
          {next.length ? <ol>{next.map(({ trip, stop }) => <li key={trip.dated_trip_id + ':' + stop.position}>
            <time dateTime={stop.expected_at}>{lisbonDateTime.format(new Date(stop.expected_at)) + repeatedLisbonOffset(Date.parse(stop.expected_at))}</time>
            <strong>{terminals.get(trip.variant_id)?.name ?? trip.line_id}</strong>
            <small>{trip.timetable_kind === 'derived' ? 'Horário de demonstração' : 'Horário programado'}</small>
            <DisruptionNotices alerts={alerts.get(trip.dated_trip_id) ?? []} />
          </li>)}</ol> : <p>Já não há partidas previstas para esta data de serviço.</p>}</section>
          <details><summary>Horário completo</summary><DepartureBoard trips={trips} stopId={stopId} alerts={alerts} /></details>
          {trips.some((trip) => trip.timetable_kind === 'derived') && <p>* Horário derivado para demonstração.</p>}
          <details className="schedule-details"><summary>Ver chegadas e detalhes das passagens</summary>
          <p>Hora de Lisboa.</p>
          <ul aria-label="Passagens previstas">{trips.flatMap((trip) => trip.stop_times.filter((stop) => stop.stop_id === stopId).map((stop) =>
            <li key={`${trip.dated_trip_id}-${stop.position}`}>
              Chegada: {stop.arrival_at != null
                ? <time dateTime={stop.arrival_at}>{lisbonDateTime.format(new Date(stop.arrival_at)) + repeatedLisbonOffset(Date.parse(stop.arrival_at))}</time>
                : 'não disponível'}
              {' · Saída: '}<time dateTime={stop.expected_at}>{lisbonDateTime.format(new Date(stop.expected_at)) + repeatedLisbonOffset(Date.parse(stop.expected_at))}</time>
              {' · '}{trip.timetable_kind === 'derived' ? 'Derivado para demonstração' : 'Oficial'}
              <DisruptionNotices alerts={alerts.get(trip.dated_trip_id) ?? []} />
            </li>))}</ul>
          </details>
        </>}
  </>
}

