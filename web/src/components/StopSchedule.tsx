import DepartureBoard from './DepartureBoard'
import { useCallback } from 'react'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import Failure from './RequestFailure'

const lisbonDateTime = new Intl.DateTimeFormat('pt-PT', {
  timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
})

export default function StopSchedule({ stopId, lineId, variantId, date }: {
  stopId: string; lineId: string; variantId: string; date: string
}) {
  const load = useCallback((signal: AbortSignal) => api.stopTrips(stopId, date, signal), [stopId, date])
  const { result, retry } = useRequest(load, 'A paragem selecionada não foi encontrada.')
  if (result.state === 'loading') return <p role="status">A carregar horários…</p>
  if (result.state === 'error') return <Failure message={result.message} retry={retry} />
  const { data } = result
  const trips = data.trips.filter((trip) => trip.line_id === lineId && trip.variant_id === variantId)
  const dayType = { working_day: 'Dia útil', saturday: 'Sábado', sunday_holiday: 'Domingo ou feriado' }[data.day_type]
  return <>
    <p>{dayType} · Data de serviço: {data.service_date}</p>
    {data.timetable && <p>{data.timetable.kind === 'derived' ? 'Horário derivado para demonstração' : 'Horário oficial'} · Válido desde {data.timetable.valid_from}</p>}
    {data.availability === 'no_timetable' ? <p>Não existe horário aplicável à data selecionada.</p>
      : data.availability === 'no_service' || trips.length === 0 ? <p>Não há viagens neste percurso e paragem para a data selecionada.</p>
        : <><DepartureBoard trips={trips} stopId={stopId} />
          {trips.some((trip) => trip.timetable_kind === 'derived') && <p>* Horário derivado para demonstração.</p>}
          <p className="board-help">Lê a hora na coluna da esquerda e os minutos na direita. Os segundos aparecem quando diferentes de zero.</p>
          <details className="schedule-details"><summary>Ver chegadas e detalhes das passagens</summary>
          <p>Horas previstas na paragem. A chegada aparece quando está disponível no horário.</p>
          <p>Horas em Europe/Lisbon. Uma viagem após a meia-noite pode passar no dia seguinte à data de serviço.</p>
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

