import { destinationTime } from '../api/stopTimes'
import { useCallback, useState, type SubmitEvent } from 'react'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import type { LineSummary, StopSummary } from '../api/types'
import NetworkSources from '../components/NetworkSources'
import Failure from '../components/RequestFailure'
import { directJourneys, findStop, matchingStops, sharedLines } from './directJourneys'

const localDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })
const localTime = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23' })
async function loadCatalog(signal: AbortSignal) {
  const [stops, lines] = await Promise.all([api.stops(signal), api.lines(signal)])
  return { stops, lines }
}
interface Query { origin: StopSummary; destination: StopSummary; date: string; lines: LineSummary[]; attempt: number }

function Results({ query }: { query: Query }) {
  const load = useCallback(async (signal: AbortSignal) => Promise.all(query.lines.map(async (line) =>
    ({ line, answer: await api.lineTrips(line.id, query.date, signal) }))), [query])
  const { result, retry } = useRequest(load, 'Uma linha da pesquisa já não está disponível.')
  return <section aria-label="Resultados da pesquisa" aria-busy={result.state === 'loading'}>
    <h2>{query.origin.name} → {query.destination.name}</h2>
    <p>Data de serviço: {query.date}. Horas em Europe/Lisbon; as datas das passagens podem ser do dia seguinte.</p>
    {result.state === 'loading' && <p role="status">A pesquisar viagens diretas…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {result.state === 'ready' && (() => {
      const journeys = directJourneys(result.data, query.origin.id, query.destination.id)
      const missing = result.data.filter(({ answer }) => answer.availability === 'no_timetable')
      return <>
        {missing.length > 0 && <p role="status">Sem horário aplicável à data para: {missing.map(({ line }) => line.code).join(', ')}.</p>}
        {journeys.length === 0 ? <p>{missing.length > 0
          ? 'Não foram encontradas viagens diretas nos horários disponíveis. Há linhas sem horário aplicável.'
          : 'Não há viagens diretas entre estas paragens na data selecionada.'}</p>
          : <><p>{journeys.length} opções diretas, ordenadas pela saída. Inclui todas as viagens da data de serviço.</p>
            <ol className="journey-results" aria-label="Viagens diretas">{journeys.map(({ line, trip, origin, destination, durationSeconds }) =>
              <li key={`${trip.dated_trip_id}-${origin.position}-${destination.position}`}>
                <h3><span className="line-color" style={{ backgroundColor: line.color }} aria-hidden="true" />{line.code} — {line.name}</h3>
                <dl className="journey-times">
                  <div><dt>Saída na origem</dt><dd><time dateTime={origin.expected_at}>{localTime.format(new Date(origin.expected_at))}</time></dd></div>
                  <div><dt>{destination.arrival_at != null ? 'Chegada ao destino' : 'Hora prevista no destino'}</dt><dd><time dateTime={destinationTime(destination)}>{localTime.format(new Date(destinationTime(destination)))}</time></dd></div>
                  <div><dt>Intervalo entre as horas previstas</dt><dd>{Math.floor(durationSeconds / 60)} min{durationSeconds % 60 ? ` ${durationSeconds % 60} s` : ''}</dd></div>
                </dl>
                <p>{trip.timetable_kind === 'derived' ? 'Horário derivado para demonstração' : 'Horário oficial'}</p>
              </li>)}</ol>
          </>}
      </>
    })()}
  </section>
}

function JourneySearch({ stops, lines }: { stops: StopSummary[]; lines: LineSummary[] }) {
  const [originText, setOriginText] = useState('')
  const [destinationText, setDestinationText] = useState('')
  const [date, setDate] = useState(() => localDate.format(new Date()))
  const [error, setError] = useState('')
  const [query, setQuery] = useState<Query | null>(null)
  const clear = () => { setQuery(null); setError('') }
  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault()
    if (matchingStops(stops, originText).length > 1 || matchingStops(stops, destinationText).length > 1) {
      setQuery(null)
      setError('Há várias paragens com esse nome. Escolhe outra paragem de origem ou destino com um nome único.')
      return
    }
    const origin = findStop(stops, originText)
    const destination = findStop(stops, destinationText)
    if (!origin || !destination) { setQuery(null); setError('Escolhe os nomes completos de duas paragens da lista.'); return }
    if (origin.id === destination.id) { setQuery(null); setError('A origem e o destino têm de ser diferentes.'); return }
    if (!date) { setQuery(null); setError('Escolhe uma data de serviço.'); return }
    setError('')
    setQuery((previous) => ({ origin, destination, date, lines: sharedLines(lines, origin, destination), attempt: (previous?.attempt ?? 0) + 1 }))
  }
  return <>
    <form onSubmit={submit} className="journey-form">
      <datalist id="journey-stops">{stops.map((stop) => <option key={stop.id} value={stop.name} />)}</datalist>
      <label htmlFor="journey-origin">Paragem de origem</label>
      <input id="journey-origin" list="journey-stops" required value={originText} onChange={(event) => { clear(); setOriginText(event.target.value) }} />
      <label htmlFor="journey-destination">Paragem de destino</label>
      <input id="journey-destination" list="journey-stops" required value={destinationText} onChange={(event) => { clear(); setDestinationText(event.target.value) }} />
      <label htmlFor="journey-date">Data da viagem</label>
      <input id="journey-date" type="date" required value={date} onChange={(event) => { clear(); setDate(event.target.value) }} />
      <button type="submit">Pesquisar viagens diretas</button>
      {error && <p role="alert" className="error">{error}</p>}
    </form>
    {query && <Results key={JSON.stringify([query.origin.id, query.destination.id, query.date, query.attempt])} query={query} />}
  </>
}

export default function JourneyPage() {
  const { result, retry } = useRequest(loadCatalog)
  return <div className="network-page">
    <h1>Pesquisar viagem</h1>
    <p>Escolhe origem, destino e data para encontrar viagens diretas, sem transbordos.</p>
    <p>Quando a chegada não está disponível, mostramos a hora prevista da paragem como referência para o destino.</p>
    {result.state === 'loading' && <p role="status">A carregar paragens…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {result.state === 'ready' && (result.data.stops.length === 0 ? <p>Não há paragens disponíveis.</p>
      : <JourneySearch stops={result.data.stops} lines={result.data.lines} />)}
    <NetworkSources />
  </div>
}
