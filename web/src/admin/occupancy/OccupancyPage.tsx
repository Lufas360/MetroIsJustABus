import { useState } from 'react'
import { AdminApiError, type AdminRequest } from '../api'
import { lisbonDay, lisbonTime } from '../lisbon'
import { readErrorText, useAdminRead } from '../useAdminRead'
import '../data.css'

// Shapes of specs/012-occupancy/contracts/http-api.md ("Staff data", "Fare-evasion indicator").
type Level = 'low' | 'medium' | 'full'
interface TripOccupancy {
  dated_trip_id: string
  line_id: string
  vehicle_id: string
  raw_count: number | null
  capacity: number | null
  seated: number | null
  level: Level | null
  out_of_range: boolean
  flagged_counts: number
  last_recorded_at: string | null
}
interface TripHistory {
  dated_trip_id: string
  active: boolean
  current_vehicle_id: string | null
  buses: {
    vehicle_id: string
    capacity: number
    seated: number
    raw_count: number
    level: Level
    flagged_counts: number
    counts: {
      stop_id: string
      boarded: number
      alighted: number
      count_after: number
      flagged: boolean
      recorded_at: string
      sequence: number
    }[]
  }[]
  unmatched: { vehicle_id: string; stop_id: string; boarded: number; alighted: number; recorded_at: string; sequence: number; reason: string }[]
}
interface Report {
  trips: { dated_trip_id: string; line_id: string; boardings: number; validated_journeys: number; difference: number }[]
  unattributed: { bus_id: string; validations: number }[]
}

export const POLL_MS = 10_000
const levelText: Record<Level, string> = { low: 'Baixa', medium: 'Média', full: 'Cheia' }

// FR-29/39/47: exact counts for operators and administrators. Passengers never reach these routes.
export default function OccupancyPage({ request }: { request: AdminRequest }) {
  const [trip, setTrip] = useState<string | null>(null)
  return <div>
    <h2>Ocupação</h2>
    <ActiveTrips request={request} onOpen={setTrip} />
    <TripLookup onOpen={setTrip} />
    {trip !== null && <TripDetail key={trip} request={request} trip={trip} onClose={() => setTrip(null)} />}
    <FareReport request={request} />
  </div>
}

function ActiveTrips({ request, onOpen }: { request: AdminRequest; onOpen: (trip: string) => void }) {
  const { data, error, loading } = useAdminRead<TripOccupancy[]>(request, '/api/v1/admin/occupancy', POLL_MS)
  return <section aria-label="Viagens em curso" aria-busy={loading}>
    <p>Contagem dos sensores das portas, atualizada a cada {POLL_MS / 1000} segundos.</p>
    {error !== undefined && <p role="alert">{readErrorText(error)}{data && ' Os valores mostrados podem estar desatualizados.'}</p>}
    {loading && <p role="status">A carregar…</p>}
    {data?.length === 0 && <p>Não há viagens em curso.</p>}
    {data && data.length > 0 && <div className="data-table"><table>
      <caption>Viagens em curso</caption>
      <thead><tr>
        <th>Viagem</th><th>Linha</th><th>Autocarro</th><th className="number">Passageiros</th>
        <th className="number">Lotação</th><th>Nível</th><th>Sensores</th><th>Última contagem</th><th>Detalhe</th>
      </tr></thead>
      <tbody>{data.map(trip => {
        const anomaly = trip.out_of_range || trip.flagged_counts > 0
        return <tr key={trip.dated_trip_id} className={anomaly ? 'flagged' : undefined}>
          <td><code>{trip.dated_trip_id}</code></td>
          <td>{trip.line_id}</td>
          <td>{trip.vehicle_id}</td>
          <td className="number">{trip.raw_count ?? 'Desconhecido'}</td>
          <td className="number">{trip.capacity === null ? '—' : `${trip.capacity} (${trip.seated} sentados)`}</td>
          <td>{trip.level ? levelText[trip.level] : '—'}</td>
          <td>{trip.out_of_range && 'Contagem atual fora dos limites. '}
            {trip.flagged_counts > 0 && `Anomalias: ${trip.flagged_counts}`}
            {!anomaly && 'Sem anomalias'}</td>
          <td>{trip.last_recorded_at ? lisbonTime(trip.last_recorded_at) : '—'}</td>
          <td><button aria-label={`Ver contagens de ${trip.dated_trip_id}`} onClick={() => onOpen(trip.dated_trip_id)}>Ver contagens</button></td>
        </tr>
      })}</tbody>
    </table></div>}
  </section>
}

function TripLookup({ onOpen }: { onOpen: (trip: string) => void }) {
  const [id, setId] = useState('')
  return <form className="data-filters" onSubmit={event => {
    event.preventDefault()
    if (id.trim()) onOpen(id.trim())
  }}>
    <h3>Consultar uma viagem, em curso ou terminada</h3>
    <label>Identificador da viagem<input required autoComplete="off" value={id} onChange={event => setId(event.target.value)} /></label>
    <button>Consultar viagem</button>
  </form>
}

function TripDetail({ request, trip, onClose }: { request: AdminRequest; trip: string; onClose: () => void }) {
  const { data, error, loading, reload } = useAdminRead<TripHistory>(
    request, `/api/v1/admin/occupancy/trips/${encodeURIComponent(trip)}`)
  const missing = error instanceof AdminApiError && error.status === 404
  return <section aria-label="Contagens da viagem" aria-busy={loading}>
    <h3>Contagens de <code>{trip}</code></h3>
    <div className="data-actions">
      <button disabled={loading} onClick={reload}>Atualizar contagens</button>
      <button onClick={onClose}>Fechar</button>
    </div>
    {loading && <p role="status">A carregar…</p>}
    {error !== undefined && <p role="alert">{missing ? 'Não há contagens guardadas para esta viagem.' : readErrorText(error)}</p>}
    {data && <p>{data.active ? 'Viagem em curso.' : 'Viagem terminada ou não iniciada.'}</p>}
    {data?.buses.map(bus => <div className="data-table" key={bus.vehicle_id}><table>
      <caption>{bus.vehicle_id}: {bus.raw_count} de {bus.capacity} passageiros, {levelText[bus.level].toLowerCase()}
        {bus.vehicle_id === data.current_vehicle_id && ' (autocarro atual)'}</caption>
      <thead><tr><th>Paragem</th><th className="number">Entradas</th><th className="number">Saídas</th>
        <th className="number">A bordo</th><th>Sensor</th><th>Data e hora</th></tr></thead>
      <tbody>{bus.counts.map(count => <tr key={`${count.recorded_at}:${count.sequence}`} className={count.flagged ? 'flagged' : undefined}>
        <td>{count.stop_id}</td><td className="number">{count.boarded}</td><td className="number">{count.alighted}</td>
        <td className="number">{count.count_after}</td><td>{count.flagged ? 'Anomalia' : 'Normal'}</td>
        <td>{lisbonTime(count.recorded_at)}</td>
      </tr>)}</tbody>
    </table></div>)}
    {data && data.unmatched.length > 0 && <div className="data-table"><table>
      <caption>Contagens não atribuídas à viagem</caption>
      <thead><tr><th>Autocarro</th><th>Paragem</th><th className="number">Entradas</th><th className="number">Saídas</th><th>Motivo</th><th>Data e hora</th></tr></thead>
      <tbody>{data.unmatched.map(count => <tr key={`${count.vehicle_id}:${count.recorded_at}:${count.sequence}`}>
        <td>{count.vehicle_id}</td><td>{count.stop_id}</td><td className="number">{count.boarded}</td>
        <td className="number">{count.alighted}</td><td>{count.reason}</td><td>{lisbonTime(count.recorded_at)}</td>
      </tr>)}</tbody>
    </table></div>}
  </section>
}

// FR-31: an indicator only. It changes neither the occupancy nor the validations.
function FareReport({ request }: { request: AdminRequest }) {
  const [date, setDate] = useState(() => lisbonDay(new Date()))
  const [line, setLine] = useState('')
  const [path, setPath] = useState<string | null>(null)
  const { data, error, loading, reload } = useAdminRead<Report>(request, path)
  return <section aria-label="Entradas e validações" aria-busy={loading}>
    <form className="data-filters" onSubmit={event => {
      event.preventDefault()
      const params = new URLSearchParams({ date })
      if (line.trim()) params.set('line', line.trim())
      setPath(`/api/v1/admin/occupancy/report?${params}`)
      reload()
    }}>
      <h3>Comparar entradas com validações</h3>
      <p>Indicador de possível fraude. Uma diferença também pode vir de erros dos sensores.</p>
      <label>Dia de serviço<input type="date" required value={date} onChange={event => setDate(event.target.value)} /></label>
      <label>Linha (opcional)<input autoComplete="off" value={line} onChange={event => setLine(event.target.value)} /></label>
      <button>Comparar</button>
    </form>
    {error !== undefined && <p role="alert">{readErrorText(error)}</p>}
    {loading && <p role="status">A carregar…</p>}
    {data?.trips.length === 0 && <p>Sem viagens com dados neste dia.</p>}
    {data && data.trips.length > 0 && <div className="data-table"><table>
      <caption>Por viagem</caption>
      <thead><tr><th>Viagem</th><th>Linha</th><th className="number">Entradas</th><th className="number">Viagens validadas</th><th className="number">Diferença</th></tr></thead>
      <tbody>{data.trips.map(trip => <tr key={trip.dated_trip_id}>
        <td><code>{trip.dated_trip_id}</code></td><td>{trip.line_id}</td><td className="number">{trip.boardings}</td>
        <td className="number">{trip.validated_journeys}</td><td className="number">{trip.difference}</td>
      </tr>)}</tbody>
    </table></div>}
    {data && data.unattributed.length > 0 && <div className="data-table"><table>
      <caption>Validações sem viagem atribuída</caption>
      <thead><tr><th>Autocarro</th><th className="number">Validações</th></tr></thead>
      <tbody>{data.unattributed.map(bus => <tr key={bus.bus_id}><td>{bus.bus_id}</td><td className="number">{bus.validations}</td></tr>)}</tbody>
    </table></div>}
  </section>
}
