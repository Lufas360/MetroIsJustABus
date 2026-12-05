import { lisbonServiceDate } from '../lisbonTime'
import StopSchedule from '../components/StopSchedule'
import MapStopBrowser from '../components/MapStopBrowser'
import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import { useOccupancy } from '../api/useOccupancy'
import { useVehicles } from '../api/useVehicles'
import { vehicleLabel } from './vehicleLabels'
import NetworkMap from '../components/NetworkMap'
import NetworkSources from '../components/NetworkSources'
import Failure from '../components/RequestFailure'
import { networkGeometry } from './networkGeometry'
import { vehiclesToGeoJson } from './vehicles'
import type { ScheduleLink } from './scheduleLinks'

const occupancyLabels = { low: 'Baixa', medium: 'Média', full: 'Elevada' } as const

async function loadNetwork(signal: AbortSignal) {
  const lines = await api.lines(signal)
  return Promise.all(lines.map((line) => api.line(line.id, signal)))
}

export default function MapPage() {
  const { result, retry } = useRequest(loadNetwork, 'Uma linha da rede não foi encontrada. Tenta carregar novamente.')
  const [requestedLine, setSelectedId] = useState(() => new URLSearchParams(window.location.search).get('line') ?? '')
  const selectedId = result.state === 'ready' && result.data.some(line => line.id === requestedLine) ? requestedLine : ''
  const [variantId, setVariantId] = useState('')
  const [clicked, setClicked] = useState<{ id: string; name: string } | null>(null)
  const [stopSearch, setStopSearch] = useState('')
  const { vehicles, mode, error } = useVehicles()
  const [showVehicles, setShowVehicles] = useState(false)
  const occupancy = useOccupancy(showVehicles)
  const tripByVehicle = new Map(occupancy.map(trip => [trip.vehicle_id, trip]))
  const allPositionsStale = vehicles.length > 0 && vehicles.every(vehicle => vehicle.stale)
  const network = useMemo(() => networkGeometry(result.state === 'ready'
    ? result.data.filter((line) => !selectedId || line.id === selectedId).map(line => selectedId ? { ...line, variants: line.variants.filter(v => v.id === (variantId || line.variants[0]?.id)) } : line) : []), [result, selectedId, variantId])
  const vehicleGeometry = useMemo(() => vehiclesToGeoJson(vehicles), [vehicles])

  const normalize = (name: string) => name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLocaleLowerCase('pt-PT').trim()
  const term = normalize(stopSearch)
  const matches = term ? network.stops.features.filter(stop => normalize(stop.properties.name).includes(term)) : []

  return <div className="map-page">
    <a className="map-tools-link" href="#map-tools">Procurar paragens e linhas <span aria-hidden="true">↓</span></a>
    <div className="map-main">
      <NetworkMap network={network} vehicles={vehicleGeometry} onStop={setClicked}
        emptyMessage={result.state === 'loading' ? 'A carregar o mapa…' : result.state === 'error'
          ? 'Não foi possível carregar o mapa. Tenta novamente no painel da rede.' : 'Não há percursos ou paragens para mostrar.'} />
    </div>
    <aside className="map-panel" aria-label="Explorar a rede">
      <header className="map-controls" id="map-tools" tabIndex={-1}>
        <div className="page-intro map-station-head"><h1>Rede Metrobus</h1><p className="map-feed" data-mode={allPositionsStale ? 'stale' : mode} role="status">{mode === 'live' ? 'Atualizações em tempo real ligadas.'
          : mode === 'connecting' ? 'A ligar as atualizações em tempo real…'
            : 'Tempo real indisponível. A consultar os autocarros periodicamente.'}
          {allPositionsStale && ' Sem posições recentes.'}</p></div>
        <section aria-label="Linhas no mapa" aria-busy={result.state === 'loading'}>
          {result.state === 'loading' && <p role="status">A carregar a rede…</p>}
          {result.state === 'error' && <Failure message={result.message} retry={retry} />}
          {result.state === 'ready' && (result.data.length === 0 ? <p>Não há linhas disponíveis.</p> : <>
            <label htmlFor="map-line">Linha no mapa</label>
            <select id="map-line" value={selectedId} onChange={(event) => { setSelectedId(event.target.value); setVariantId(''); setClicked(null) }}>
              <option value="">Todas as linhas</option>
              {result.data.map((line) => <option key={line.id} value={line.id}>{line.code} — {line.name}</option>)}
            </select>
            {result.data.filter((line) => !selectedId || selectedId === line.id).some((line) => line.variants.some((variant) => variant.shape.length < 2))
              && <p>Alguns percursos não têm traçado disponível; as suas paragens continuam visíveis.</p>}
            <div className="map-station-search">
              <label htmlFor="find-station">Procurar paragem {selectedId ? 'nesta linha' : 'na rede'}</label>
              <input id="find-station" type="search" value={stopSearch} onChange={event => setStopSearch(event.target.value)} />
              {term && <><p role="status">{matches.length ? 'Resultados: ' + matches.length : 'Nenhuma paragem encontrada.'}</p>
                <ul>{matches.map(stop => <li key={JSON.stringify([stop.properties.stopId, stop.geometry.coordinates])}>
                  <strong>{stop.properties.name}</strong>
                  {(JSON.parse(stop.properties.scheduleLinks) as ScheduleLink[]).map(link =>
                    <Link key={link.href} to={link.href}>Horários: {link.label}</Link>)}
                </li>)}</ul></>}
            </div>
            <ul aria-label="Legenda das linhas">{result.data.filter((line) => !selectedId || selectedId === line.id).map((line) =>
              <li key={line.id}><span className="line-color" style={{ backgroundColor: line.color }} aria-hidden="true" />{line.code} — {line.name}</li>)}</ul>
            {!selectedId && !term && <details><summary>Paragens visíveis</summary>
              <ul>{network.stops.features.map((stop) => <li key={JSON.stringify([stop.properties.stopId, stop.geometry.coordinates])}>
                {stop.properties.name} · {stop.properties.codes}
                <ul>{(JSON.parse(stop.properties.scheduleLinks) as ScheduleLink[]).map((link) =>
                  <li key={link.href}><Link to={link.href}>Horários: {link.label}</Link></li>)}</ul>
              </li>)}</ul>
            </details>}
          </>)}
          <p><Link to={selectedId ? `/network?line=${encodeURIComponent(selectedId)}` : '/network'}>Consultar paragens e horários</Link></p>
        </section>
      </header>
      {clicked && result.state === 'ready' && <section className="map-stop-browser" aria-label="Partidas da paragem no mapa">
        <StopSchedule key={clicked.id} station={clicked.name} stopId={clicked.id} lineId={selectedId || undefined}
          destinations={Object.fromEntries(result.data.flatMap(line => line.variants.map(v => [v.id, v.stops.find(s => s.stop_id === v.destination_stop_id)?.name ?? v.destination_stop_id])))}
          date={lisbonServiceDate()} />
      </section>}
      {result.state === 'ready' && (selectedId
        ? result.data.filter((line) => line.id === selectedId).map((line) => <MapStopBrowser key={line.id} line={line} onVariant={id => { setVariantId(id); setClicked(null) }} />)
        : <p className="map-stop-hint">Escolhe uma linha para consultar as paragens e as saídas neste painel.</p>)}
      <details className="vehicle-details" onToggle={event => setShowVehicles(event.currentTarget.open)}><summary>Autocarros em circulação</summary>
      <section aria-label="Autocarros">
        <h2>Autocarros</h2>

        <p>Os autocarros amarelos têm posição recente; os cinzentos indicam a última posição conhecida.</p>
        {error && <p role="alert" className="error">Dados dos autocarros indisponíveis: {error}</p>}
        <ul>{vehicles.map(vehicle => {
          const trip = tripByVehicle.get(vehicle.vehicle_id)
          const level = !vehicle.stale && trip?.dated_trip_id === vehicle.trip_id ? trip?.occupancy_level : null
          return <li key={vehicle.vehicle_id}>
            {vehicleLabel(vehicle)} <small>· Ocupação: {level ? occupancyLabels[level] ?? 'Sem dados' : 'Sem dados'}</small>
          </li>
        })}</ul>
      </section>
      </details>
      <NetworkSources />
    </aside>
  </div>
}
