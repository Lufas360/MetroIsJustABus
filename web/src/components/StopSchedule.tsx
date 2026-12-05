import DepartureBoard from './DepartureBoard'
import { useCallback, useEffect, useState } from 'react'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import Failure from './RequestFailure'

const lisbonDateTime = new Intl.DateTimeFormat('pt-PT', {
  timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
})

export default function StopSchedule({ stopId, lineId, variantId, date, destinations, station }: {
  stopId: string; lineId?: string; variantId?: string; date: string; destinations: Record<string, string>; station: string
}) {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 10000)
    return () => clearInterval(timer)
  }, [])
  const load = useCallback((signal: AbortSignal) => api.stopTrips(stopId, date, signal), [stopId, date])
  const { result, retry } = useRequest(load, 'A paragem selecionada não foi encontrada.')
  if (result.state === 'loading') return <p role="status">A carregar horários…</p>
  if (result.state === 'error') return <Failure message={result.message} retry={retry} />
  const { data } = result
  const trips = data.trips.filter((trip) => (!lineId || trip.line_id === lineId) && (!variantId || trip.variant_id === variantId))
  const next = trips.flatMap(trip => trip.stop_times.filter(stop => stop.stop_id === stopId && Date.parse(stop.expected_at) >= now)
    .map(stop => ({ trip, stop }))).sort((a, b) => Date.parse(a.stop.expected_at) - Date.parse(b.stop.expected_at)).slice(0, 3)
  const dayType = { working_day: 'Dia útil', saturday: 'Sábado', sunday_holiday: 'Domingo ou feriado' }[data.day_type]
  return <>
    <p>{dayType} · Data de serviço: {data.service_date}</p>
    {data.timetable && <p>{data.timetable.kind === 'derived' ? 'Horário derivado para demonstração' : 'Horário oficial'} · Válido desde {data.timetable.valid_from}</p>}
    {data.availability === 'no_timetable' ? <p>Não existe horário aplicável à data selecionada.</p>
      : data.availability === 'no_service' || trips.length === 0 ? <p>Não há viagens neste percurso e paragem para a data selecionada.</p>
        : <><section className="next-board"><h3>Próximas partidas · {station}</h3>
          {next.length ? <ol>{next.map(({ trip, stop }) => <li key={trip.dated_trip_id + ':' + stop.position}>
            <time dateTime={stop.expected_at}>{lisbonDateTime.format(new Date(stop.expected_at))}</time>
            <strong>{destinations[trip.variant_id] ?? trip.line_id}</strong>
            <small>{trip.timetable_kind === 'derived' ? 'Horário de demonstração' : 'Horário programado'}</small>
          </li>)}</ol> : <p>Já não há partidas previstas para esta data de serviço.</p>}</section>
          <details><summary>Horário completo</summary><DepartureBoard trips={trips} stopId={stopId} /></details>
          {trips.some((trip) => trip.timetable_kind === 'derived') && <p>* Horário derivado para demonstração.</p>}
          <details className="schedule-details"><summary>Ver chegadas e detalhes das passagens</summary>
          <p>Hora de Lisboa.</p>
          <ul aria-label="Passagens previstas">{trips.flatMap((trip) => trip.stop_times.filter((stop) => stop.stop_id === stopId).map((stop) =>
            <li key={`${trip.dated_trip_id}-${stop.position}`}>
              Chegada: {stop.arrival_at != null
                ? <time dateTime={stop.arrival_at}>{lisbonDateTime.format(new Date(stop.arrival_at))}</time>
                : 'não disponível'}
              {' · Saída: '}<time dateTime={stop.expected_at}>{lisbonDateTime.format(new Date(stop.expected_at))}</time>
              {' · '}{trip.timetable_kind === 'derived' ? 'Derivado para demonstração' : 'Oficial'}
            </li>))}</ul>
          </details>
        </>}
  </>
}

