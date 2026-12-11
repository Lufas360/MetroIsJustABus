import { useDisruptions } from '../api/disruptions'
import DisruptionNotices from '../components/DisruptionNotices'
import { journeyAlerts } from './disruptionApplicability'
import { destinationTime } from '../api/stopTimes'
import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode, type SubmitEvent } from 'react'
import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import type { LineSummary, StopSummary } from '../api/types'
import NetworkSources from '../components/NetworkSources'
import Failure from '../components/RequestFailure'
import { directJourneys, findStop, matchingStops, sharedLines } from './directJourneys'
import { gsap } from 'gsap'
import { repeatedLisbonOffset } from '../lisbonTime'

const localDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })
const localTime = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23' })
const clockTime = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
const calendarDate = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })

function JourneyTime({ at, serviceDate }: { at: string; serviceDate: string }) {
  const date = new Date(at)
  const day = localDate.format(date)
  const offset = repeatedLisbonOffset(date.getTime())
  const label = localTime.format(date) + offset
  return <time dateTime={at} aria-label={label} title={label}>
    {clockTime.format(date) + offset}
    {day !== serviceDate && <small>{calendarDate.format(date)}</small>}
  </time>
}
async function loadCatalog(signal: AbortSignal) {
  const [stops, lines] = await Promise.all([api.stops(signal), api.lines(signal)])
  return { stops, lines }
}
interface Query { origin: StopSummary; destination: StopSummary; date: string; lines: LineSummary[]; attempt: number }

function JourneyHero({ children }: { children: ReactNode }) {
  return <header className="atrium-hero">
    <div className="atrium-heading content-page">
      <div className="journey-intro">
        <h1>Planear viagem</h1>
        <p>Encontra viagens diretas nos horários do Metrobus.</p>
      </div>
      {children}
    </div>
  </header>
}

function Results({ query }: { query: Query }) {
  const board = useRef<HTMLElement>(null)
  const disruptions = useDisruptions(query.lines.length > 0)
  const load = useCallback(async (signal: AbortSignal) => Promise.all(query.lines.map(async (line) =>
    ({ line, answer: await api.lineTrips(line.id, query.date, signal) }))), [query])
  const { result, retry } = useRequest(load, 'Uma linha da pesquisa já não está disponível.')
  useEffect(() => {
    board.current?.focus({ preventScroll: true })
    board.current?.scrollIntoView?.({ block: 'start' })
  }, [])
  useEffect(() => {
    if (result.state !== 'ready' || !board.current || !window.matchMedia) return
    const firstResults = [...board.current.querySelectorAll('.journey-results > li')].slice(0, 3)
    if (!firstResults.length) return
    const motion = gsap.matchMedia()
    motion.add('(prefers-reduced-motion: no-preference)', () => {
      gsap.from(firstResults, { y: 10, duration: .38, stagger: .045, ease: 'expo.out' })
    }, board.current)
    return () => motion.revert()
  }, [result.state])
  return <section ref={board} tabIndex={-1} className="journey-board" aria-label="Resultados da pesquisa" aria-busy={result.state === 'loading'}>
    <h2>{query.origin.name} → {query.destination.name}</h2>
    <p>Data de serviço: {query.date}. Hora de Lisboa.</p>
    {result.state === 'loading' && <p role="status">A pesquisar viagens diretas…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {disruptions.stale && <p role="status">{disruptions.failed ? 'Não foi possível atualizar os avisos de serviço.' : 'As perturbações automáticas podem estar desatualizadas.'}</p>}
    {result.state === 'ready' && (() => {
      const journeys = directJourneys(result.data, query.origin.id, query.destination.id)
      const nextDeparture = query.date === localDate.format(new Date())
        ? journeys.find(({ origin, trip }) => Date.parse(origin.expected_at) >= Date.now()
          && !journeyAlerts(disruptions.items, trip).some(alert => alert.kind === 'cancellation')) : undefined
      const missing = result.data.filter(({ answer }) => answer.availability === 'no_timetable')
      return <>
        {missing.length > 0 && <p role="status">Sem horário aplicável à data para: {missing.map(({ line }) => line.code).join(', ')}.</p>}
        {journeys.length === 0 ? <p>{missing.length > 0
          ? 'Não foram encontradas viagens diretas nos horários disponíveis. Há linhas sem horário aplicável.'
          : 'Não há viagens diretas entre estas paragens na data selecionada.'}</p>
          : <><p>{journeys.length} {journeys.length === 1 ? 'viagem direta' : 'viagens diretas'}.</p>
            <ol className="journey-results" aria-label="Viagens diretas">{journeys.map(({ line, trip, origin, destination, durationSeconds }) =>
              <li key={`${trip.dated_trip_id}-${origin.position}-${destination.position}`} style={{ '--line-color': line.color } as CSSProperties}>
                <h3><span className="line-color" style={{ backgroundColor: line.color }} aria-hidden="true" />{line.code} — {line.name}</h3>
                <DisruptionNotices alerts={journeyAlerts(disruptions.items, trip)} />
                {origin === nextDeparture?.origin && <strong className="next-departure">Próxima partida prevista</strong>}
                <dl className="journey-times">
                  <div><dt>Saída na origem</dt><dd><JourneyTime at={origin.expected_at} serviceDate={query.date} /></dd></div>
                  <div><dt>{destination.arrival_at != null ? 'Chegada ao destino' : 'Hora prevista no destino'}</dt><dd><JourneyTime at={destinationTime(destination)} serviceDate={query.date} /></dd></div>
                  <div className="journey-duration"><dt>Duração prevista</dt><dd>{Math.floor(durationSeconds / 60)} min{durationSeconds % 60 ? ` ${durationSeconds % 60} s` : ''}</dd></div>
                </dl>
                <p>{trip.timetable_kind === 'derived' ? 'Horário derivado para demonstração' : 'Horário oficial'}</p>
                <details className="journey-route">
                  <summary>Ver percurso</summary>
                  <ol aria-label="Paragens da viagem">
                    {trip.stop_times.filter((stop) => stop.position >= origin.position && stop.position <= destination.position)
                      .sort((a, b) => a.position - b.position).map((stop) => <li key={stop.position}>{stop.name}</li>)}
                  </ol>
                  <a href={`/map?line=${encodeURIComponent(line.id)}`}>Abrir linha no mapa →</a>
                </details>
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
    <JourneyHero><form onSubmit={submit} className="journey-form">
      <datalist id="journey-stops">{stops.map((stop) => <option key={stop.id} value={stop.name} label={lines.filter((line) => stop.lines.includes(line.id)).map((line) => line.code).join(' · ')} />)}</datalist>
      <div className="journey-stops">
        <div className="journey-field">
          <label htmlFor="journey-origin">Paragem de origem</label>
          <input id="journey-origin" list="journey-stops" placeholder="Escolhe a partida" required value={originText} onChange={(event) => { clear(); setOriginText(event.target.value) }} />
        </div>
        <div className="journey-field">
          <label htmlFor="journey-destination">Paragem de destino</label>
          <input id="journey-destination" list="journey-stops" placeholder="Escolhe a chegada" required value={destinationText} onChange={(event) => { clear(); setDestinationText(event.target.value) }} />
        </div>
        <button type="button" className="swap-stops" aria-label="Trocar origem e destino" title="Trocar origem e destino" onClick={() => { clear(); setOriginText(destinationText); setDestinationText(originText) }}>
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true"><path d="M7 20V4m-4 4 4-4 4 4m6-4v16m-4-4 4 4 4-4" /></svg>
        </button>
      </div>
      <div className="journey-field">
        <label htmlFor="journey-date">Data da viagem</label>
        <input id="journey-date" type="date" required value={date} onChange={(event) => { clear(); setDate(event.target.value) }} />
      </div>
      <button type="submit">Ver viagens <span aria-hidden="true">→</span></button>
      {error && <p role="alert" className="error">{error}</p>}
    </form></JourneyHero>
    {query && <div className="content-page journey-result-page">
      <Results key={JSON.stringify([query.origin.id, query.destination.id, query.date, query.attempt])} query={query} />
    </div>}
  </>
}

export default function JourneyPage() {
  const { result, retry } = useRequest(loadCatalog)
  const lines = result.state === 'ready' ? result.data.lines : []
  return <div className="atrium">
    {result.state === 'ready' && result.data.stops.length > 0
      ? <JourneySearch stops={result.data.stops} lines={lines} />
      : <JourneyHero>
        {result.state === 'loading' && <p role="status">A carregar paragens…</p>}
        {result.state === 'error' && <Failure message={result.message} retry={retry} />}
        {result.state === 'ready' && <p>Não há paragens disponíveis.</p>}
      </JourneyHero>}
    <div className="content-page atrium-content">
      {lines.length > 0 && <section className="station-directory">
        <header><h2>Explorar a rede</h2><a href="/network">Paragens e horários →</a></header>
        <div className="line-platforms">{lines.map(line => <a key={line.id} href={`/map?line=${encodeURIComponent(line.id)}`} style={{ "--line-color": line.color } as CSSProperties}>
          <strong className="line-code">{line.code}</strong><span>{line.name}</span><span aria-hidden="true">↗</span>
        </a>)}</div>
      </section>}
      <NetworkSources />
      <p className="photo-credit">Fotografia do Metrobus na Lousã por <a href="https://commons.wikimedia.org/wiki/File:Metrocarro_Estacao_Lousa_2025.jpg">Petnog</a> · <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a> · enquadramento recortado</p>
    </div>
  </div>
}
