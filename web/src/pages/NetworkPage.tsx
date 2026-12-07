import StopSchedule from '../components/StopSchedule'
import { useCallback, useRef, useState, type CSSProperties } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import Failure from '../components/RequestFailure'
import NetworkSources from '../components/NetworkSources'
import type { LineDetail, LineSummary, LineVariant } from '../api/types'
import type { ScheduleSelection } from './scheduleLinks'

function LineName({ line }: { line: LineSummary }) {
  return <><span className="line-code" style={{ '--line-color': line.color } as CSSProperties}>{line.code}</span><span>{line.name}</span></>
}

function variantLabel(variant: LineVariant) {
  const name = (id: string) => variant.stops.find((stop) => stop.stop_id === id)?.name ?? id
  return `${name(variant.origin_stop_id)} → ${name(variant.destination_stop_id)}`
}

const lisbonDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })

function Schedule({ lineId, variant, initialStopId = '', date }: { lineId: string; variant: LineVariant; initialStopId?: string; date: string }) {
  const [stopId, setStopId] = useState(initialStopId)
  const stops = [...variant.stops].sort((a, b) => a.position - b.position)
  const active = stops.find((stop) => stop.stop_id === stopId)
  const destination = stops.find((stop) => stop.stop_id === variant.destination_stop_id)?.name ?? variant.destination_stop_id
  return <section aria-label="Horários por paragem">
    {stopId && !active && <p role="alert">A paragem indicada não pertence a este percurso. Escolhe outra paragem.</p>}
    <ol className="timetable-stops" role="list" aria-label="Paragens do percurso">{stops.map(stop => {
      const selected = active?.position === stop.position
      return <li key={stop.position}>
        <button className="timetable-stop" type="button" aria-expanded={selected}
          aria-controls={selected && date ? 'selected-stop-schedule' : undefined}
          onClick={() => setStopId(selected ? '' : stop.stop_id)}>{stop.name}</button>
        {selected && date && <div id="selected-stop-schedule" className="timetable-stop-schedule">
          <StopSchedule station={stop.name} destinations={{ [variant.id]: destination }}
            key={date} stopId={stop.stop_id} lineId={lineId} variantId={variant.id} date={date} />
        </div>}
      </li>
    })}</ol>
  </section>
}

function Stops({ line, initial, onClose }: { line: LineDetail; initial: ScheduleSelection; onClose: () => void }) {
  const [selection, setSelection] = useState({ variantId: initial.variantId || line.variants[0]?.id || '', stopId: initial.stopId })
  const [date, setDate] = useState(() => initial.date ?? lisbonDate.format(new Date()))
  const { variantId } = selection
  const variant = line.variants.find((item) => item.id === variantId)
  return <div style={{ '--line-color': line.color } as CSSProperties}>
    <header className="timetable-route-heading">
      <div>
        <h2>{variant ? variantLabel(variant) : `${line.code} — ${line.name}`}</h2>
        {variant && <p>{variant.stops.length} {variant.stops.length === 1 ? 'paragem' : 'paragens'}</p>}
      </div>
      <button type="button" className="timetable-close" onClick={onClose}>Fechar</button>
    </header>
    {line.variants.length === 0 ? <p>Esta linha não tem percursos disponíveis.</p> : <>
      <div className="schedule-fields">
        <div>
          <label htmlFor="variant">Percurso e sentido</label>
          <select id="variant" value={variant ? variantId : ''} onChange={(event) => {
            setSelection({ variantId: event.target.value, stopId: '' })
            setDate(initial.date ?? lisbonDate.format(new Date()))
          }}>
            {!variant && <option value="">Escolhe um percurso</option>}
            {line.variants.map((item) => <option key={item.id} value={item.id}>{variantLabel(item)}</option>)}
          </select>
        </div>
        <div>
          <label htmlFor="service-date">Data de serviço</label>
          <input id="service-date" type="date" required value={date} onChange={(event) => setDate(event.target.value)} />
        </div>
      </div>
      {variantId && !variant && <p role="alert">O percurso indicado não pertence a esta linha. Escolhe outro percurso.</p>}
      {!date && <p role="alert">Escolhe uma data de serviço válida.</p>}
      {variant && (variant.stops.length > 0
        ? <Schedule key={variant.id} lineId={line.id} variant={variant} initialStopId={selection.stopId} date={date} />
        : <p>Este percurso não tem paragens disponíveis.</p>)}
    </>}
  </div>
}

function LinePanel({ id, initial, onClose }: { id: string; initial: ScheduleSelection; onClose: () => void }) {
  const load = useCallback((signal: AbortSignal) => api.line(id, signal), [id])
  const { result, retry } = useRequest(load)
  return <section className="line-detail" aria-label="Detalhe da linha" aria-busy={result.state === 'loading'}>
    {result.state === 'loading' && <p role="status">A carregar paragens…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {result.state === 'ready' && <Stops line={result.data} initial={initial} onClose={onClose} />}
  </section>
}

export default function NetworkPage() {
  const [params] = useSearchParams()
  const candidate = params.get('date') ?? ''
  const instant = Date.parse(candidate + 'T12:00:00Z')
  const date = Number.isFinite(instant) && new Date(instant).toISOString().slice(0, 10) === candidate ? candidate : undefined
  return <NetworkBrowser key={params.toString()} initial={{ lineId: params.get('line') ?? '', variantId: params.get('variant') ?? '', stopId: params.get('stop') ?? '', date }} />
}

function NetworkBrowser({ initial }: { initial: ScheduleSelection }) {
  const { result, retry } = useRequest(api.lines)
  const [selection, setSelection] = useState(initial)
  const lineList = useRef<HTMLUListElement>(null)
  const selectedId = selection.lineId
  return <div className="content-page timetable-page">
    <header className="page-intro">
      <h1>Linhas e horários</h1><Link to={selectedId ? `/map?line=${encodeURIComponent(selectedId)}` : '/map'}>{selectedId ? 'Ver linha no mapa' : 'Abrir mapa da rede'} ↗</Link>
    </header>
    <div className="network-columns">
      <section aria-label="Linhas" aria-busy={result.state === 'loading'}>
        <h2>Escolhe a linha</h2>
        {result.state === 'loading' && <p role="status">A carregar linhas…</p>}
        {result.state === 'error' && <Failure message={result.message} retry={retry} />}
        {result.state === 'ready' && (result.data.length === 0 ? <p>Não há linhas disponíveis.</p>
          : <ul ref={lineList} className="line-list">{result.data.map((line) => <li key={line.id}>
            <button aria-label={`${line.code} — ${line.name}`} aria-pressed={selectedId === line.id} onClick={() => setSelection({ lineId: line.id, variantId: '', stopId: '' })}><LineName line={line} /></button>
          </li>)}</ul>)}
      </section>
      {selectedId ? <LinePanel key={`${selectedId}-${selection.variantId}-${selection.stopId}`} id={selectedId} initial={selection} onClose={() => {
        lineList.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()
        setSelection({ lineId: '', variantId: '', stopId: '' })
      }} />
        : <div className="line-detail schedule-prompt"><h2>Partidas por paragem</h2><p>Seleciona uma linha para consultar as partidas.</p></div>}
    </div>
    <NetworkSources />
  </div>
}
