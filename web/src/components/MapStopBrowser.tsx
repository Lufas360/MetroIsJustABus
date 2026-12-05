import { useState } from 'react'
import type { LineDetail } from '../api/types'
import StopSchedule from './StopSchedule'

const today = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })

export default function MapStopBrowser({ line, onVariant }: { line: LineDetail; onVariant: (id: string) => void }) {
  const [selection, setSelection] = useState({ variantId: line.variants[0]?.id ?? '', stopId: '' })
  const [date, setDate] = useState(() => today.format(new Date()))
  const variant = line.variants.find((item) => item.id === selection.variantId)
  const stop = variant?.stops.find((item) => item.stop_id === selection.stopId)
  return <section className="map-stop-browser" aria-label="Paragens da linha selecionada">
    <h2>{line.code} — Paragens e saídas</h2>
    {line.variants.length === 0 ? <p>Esta linha não tem percursos disponíveis.</p> : <>
      <label htmlFor="map-variant">Percurso e sentido</label>
      <select id="map-variant" value={selection.variantId} onChange={(event) => { setSelection({ variantId: event.target.value, stopId: '' }); onVariant(event.target.value) }}>
        {line.variants.map((item) => {
          const name = (id: string) => item.stops.find((s) => s.stop_id === id)?.name ?? id
          return <option key={item.id} value={item.id}>{name(item.origin_stop_id)} → {name(item.destination_stop_id)}</option>
        })}
      </select>
      <label htmlFor="map-stop">Paragem</label>
      <select id="map-stop" value={selection.stopId} onChange={(event) => setSelection({ ...selection, stopId: event.target.value })}>
        <option value="">Escolhe uma paragem</option>
        {[...(variant?.stops ?? [])].sort((a, b) => a.position - b.position).map((item) => <option key={item.position} value={item.stop_id}>{item.name}</option>)}
      </select>
      {!variant?.stops.length ? <p>Não há paragens disponíveis neste percurso.</p>
        : !stop && <ol className="map-stop-list">{[...variant.stops].sort((a, b) => a.position - b.position).map((item) =>
          <li key={`${item.position}-${item.stop_id}`}><button type="button" aria-pressed={selection.stopId === item.stop_id}
            onClick={() => setSelection({ variantId: variant.id, stopId: item.stop_id })}>{item.name}</button></li>)}</ol>}
      {stop && variant && <section className="map-stop-times" aria-label={`Saídas de ${stop.name}`}>
        <h3>Saídas de {stop.name}</h3>
        <label htmlFor="map-service-date">Data das saídas</label>
        <input id="map-service-date" type="date" required value={date} onChange={(event) => setDate(event.target.value)} />
        {!date ? <p role="alert">Escolhe uma data de serviço válida.</p>
          : <StopSchedule station={variant.stops.find(s => s.stop_id === selection.stopId)?.name ?? 'Paragem'} destinations={{ [variant.id]: variant.stops.find(s => s.stop_id === variant.destination_stop_id)?.name ?? variant.destination_stop_id }} key={`${variant.id}-${stop.stop_id}-${date}`} stopId={stop.stop_id} lineId={line.id} variantId={variant.id} date={date} />}
      </section>}
    </>}
  </section>
}
