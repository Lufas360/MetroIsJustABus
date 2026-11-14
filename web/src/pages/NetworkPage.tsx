import StopSchedule from '../components/StopSchedule'
import { useCallback, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import Failure from '../components/RequestFailure'
import NetworkSources from '../components/NetworkSources'
import type { LineDetail, LineSummary, LineVariant } from '../api/types'
import type { ScheduleSelection } from './scheduleLinks'

function LineName({ line }: { line: LineSummary }) {
  return <><span className="line-color" style={{ backgroundColor: line.color }} aria-hidden="true" />{line.code} — {line.name}</>
}

function variantLabel(variant: LineVariant) {
  const name = (id: string) => variant.stops.find((stop) => stop.stop_id === id)?.name ?? id
  return `${name(variant.origin_stop_id)} → ${name(variant.destination_stop_id)}`
}

const lisbonDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })

function Schedule({ lineId, variant, initialStopId = '' }: { lineId: string; variant: LineVariant; initialStopId?: string }) {
  const [stopId, setStopId] = useState(initialStopId)
  const validStop = variant.stops.some((stop) => stop.stop_id === stopId)
  const [date, setDate] = useState(() => lisbonDate.format(new Date()))
  return <section aria-label="Horários por paragem">
    <h3>Horários por paragem</h3>
    <label htmlFor="schedule-stop">Paragem</label>
    {stopId && !validStop && <p role="alert">A paragem indicada não pertence a este percurso. Escolhe outra paragem.</p>}
    <select id="schedule-stop" value={validStop ? stopId : ''} onChange={(event) => setStopId(event.target.value)}>
      <option value="">Escolhe uma paragem</option>
      {[...variant.stops].sort((a, b) => a.position - b.position).map((stop) =>
        <option key={`${stop.position}-${stop.stop_id}`} value={stop.stop_id}>{stop.name}</option>)}
    </select>
    <label htmlFor="service-date">Data de serviço</label>
    <input id="service-date" type="date" required value={date} onChange={(event) => setDate(event.target.value)} />
    {!date && <p role="alert">Escolhe uma data de serviço válida.</p>}
    {validStop && date && <StopSchedule key={`${stopId}-${date}`} stopId={stopId} lineId={lineId} variantId={variant.id} date={date} />}
  </section>
}

function Stops({ line, initial }: { line: LineDetail; initial: ScheduleSelection }) {
  const [selection, setSelection] = useState({ variantId: initial.variantId || line.variants[0]?.id || '', stopId: initial.stopId })
  const { variantId } = selection
  const variant = line.variants.find((item) => item.id === variantId)
  return <>
    <h2><LineName line={line} /></h2>
    {line.variants.length === 0 ? <p>Esta linha não tem percursos disponíveis.</p> : <>
      <label htmlFor="variant">Percurso e sentido</label>
      {variantId && !variant && <p role="alert">O percurso indicado não pertence a esta linha. Escolhe outro percurso.</p>}
      <select id="variant" value={variant ? variantId : ''} onChange={(event) => setSelection({ variantId: event.target.value, stopId: '' })}>
        {!variant && <option value="">Escolhe um percurso</option>}
        {line.variants.map((item) => <option key={item.id} value={item.id}>{variantLabel(item)}</option>)}
      </select>
      <h3>Paragens por ordem de viagem</h3>
      {variant && variant.stops.length > 0
        ? <ol>{[...variant.stops].sort((a, b) => a.position - b.position).map((stop) =>
          <li key={`${stop.position}-${stop.stop_id}`}>{stop.name}</li>)}</ol>
        : <p>Este percurso não tem paragens disponíveis.</p>}
      {variant && variant.stops.length > 0 && <Schedule key={variant.id} lineId={line.id} variant={variant} initialStopId={selection.stopId} />}
    </>}
  </>
}

function LinePanel({ id, initial }: { id: string; initial: ScheduleSelection }) {
  const load = useCallback((signal: AbortSignal) => api.line(id, signal), [id])
  const { result, retry } = useRequest(load)
  return <section aria-label="Detalhe da linha" aria-busy={result.state === 'loading'}>
    {result.state === 'loading' && <p role="status">A carregar paragens…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {result.state === 'ready' && <Stops line={result.data} initial={initial} />}
  </section>
}

export default function NetworkPage() {
  const [params] = useSearchParams()
  return <NetworkBrowser key={params.toString()} initial={{ lineId: params.get('line') ?? '', variantId: params.get('variant') ?? '', stopId: params.get('stop') ?? '' }} />
}

function NetworkBrowser({ initial }: { initial: ScheduleSelection }) {
  const { result, retry } = useRequest(api.lines)
  const [selection, setSelection] = useState(initial)
  const selectedId = selection.lineId
  return <div className="network-page">
    <h1>Linhas e paragens</h1>
    <p>Escolhe uma linha e depois o percurso para consultar as paragens.</p>
    <div className="network-columns">
      <section aria-label="Linhas" aria-busy={result.state === 'loading'}>
        <h2>Linhas</h2>
        {result.state === 'loading' && <p role="status">A carregar linhas…</p>}
        {result.state === 'error' && <Failure message={result.message} retry={retry} />}
        {result.state === 'ready' && (result.data.length === 0 ? <p>Não há linhas disponíveis.</p>
          : <ul className="line-list">{result.data.map((line) => <li key={line.id}>
            <button aria-pressed={selectedId === line.id} onClick={() => setSelection({ lineId: line.id, variantId: '', stopId: '' })}><LineName line={line} /></button>
          </li>)}</ul>)}
      </section>
      {selectedId ? <LinePanel key={`${selectedId}-${selection.variantId}-${selection.stopId}`} id={selectedId} initial={selection} /> : <p>Seleciona uma linha para ver as paragens.</p>}
    </div>
    <NetworkSources />
  </div>
}
