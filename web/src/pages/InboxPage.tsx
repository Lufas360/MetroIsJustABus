import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import { useCallback, useContext, useEffect, useRef, useState, type FormEvent } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useAuth } from '../auth/context'
import { InboxContext, type InboxState } from '../api/inboxContext'
import { inboxFetch, InboxUnauthorized, type Subscription, type TargetKind } from '../api/inbox'

const serviceDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })
const dates = new Intl.DateTimeFormat('pt-PT', {
  timeZone: 'Europe/Lisbon', dateStyle: 'medium', timeStyle: 'short',
})
const REQUEST_TIMEOUT = 10000
const kinds = { line: 'Linha', stop: 'Paragem', trip: 'Viagem' } as const

export default function InboxPage({ subscriptions = false }: { subscriptions?: boolean }) {
  const [params] = useSearchParams()
  const filter = params.get('filter') === 'all' ? '?filter=all' : ''
  const { state } = useAuth()
  const inbox = useContext(InboxContext)
  if (state.status === 'restoring') return <p className="content-page" role="status">A confirmar a sessão…</p>
  return <section className="content-page">
    <header className="page-intro"><h1>{subscriptions ? 'Gerir subscrições' : 'Notificações'}</h1></header>
    {state.status === 'authenticated' && state.user.role === 'passenger'
      ? inbox && !inbox.expired && (subscriptions
        ? <><Link to={'/notifications' + filter}>Voltar às notificações</Link>
          <Subscriptions key={state.user.id + ':' + state.token} token={state.token} endSession={inbox.endSession} /></>
        : <PassengerInbox inbox={inbox} all={!!filter} />)
      : <p>A caixa de notificações é para passageiros. <Link to="/login" state={{ returnTo: '/notifications' + (subscriptions ? '/subscriptions' : '') + filter }}>Iniciar sessão</Link></p>}
  </section>
}

function PassengerInbox({ inbox, all }: { inbox: InboxState; all: boolean }) {
  const { items, loading, error, retry, markRead, markingRead, readError } = inbox
  const unread = items.filter(item => !item.read_at)
  const visible = all ? items : unread
  return <>
    <nav aria-label="Filtrar notificações" className="portal-actions">
      <Link to="/notifications" aria-current={!all ? 'page' : undefined}>Por ler ({unread.length})</Link>
      <Link to="/notifications?filter=all" aria-current={all ? 'page' : undefined}>Todas ({items.length})</Link>
      <Link to={'/notifications/subscriptions' + (all ? '?filter=all' : '')}>Gerir subscrições</Link>
    </nav>
    {error && <p role="alert">{error} <button type="button" disabled={markingRead} onClick={retry}>Tentar novamente</button></p>}
    {readError && <p role="alert">{readError}</p>}
    <section aria-labelledby="inbox-title">
      <h2 id="inbox-title">Caixa de entrada</h2>
      {loading ? <p role="status">A carregar notificações…</p> : visible.length === 0 && <p>{all ? 'Ainda não tens notificações.' : 'Não tens notificações por ler.'}</p>}
      <ol aria-label="Notificações recebidas">{[...visible].reverse().map(item => <li key={item.id}>
        <h3>{item.title}</h3>
        <p>{item.body}</p>
        <time dateTime={item.created_at}>{dates.format(new Date(item.created_at))}</time>
        {!item.read_at && <button type="button" disabled={markingRead}
          onClick={() => void markRead(item.id)}>Marcar como lida</button>}
      </li>)}</ol>
    </section>
  </>
}

function Subscriptions({ token, endSession }: { token: string; endSession: InboxState['endSession'] }) {
  const [subscriptions, setSubscriptions] = useState<Subscription[] | null>(null)
  const [listState, setListState] = useState<'loading' | 'ready' | 'failed'>('loading')
  const [subscriptionBusy, setSubscriptionBusy] = useState(false)
  const [subscriptionError, setSubscriptionError] = useState('')
  const subscriptionSession = useRef<AbortController | null>(null)
  const subscriptionRequest = useRef<AbortSignal | null>(null)
  const [kind, setKind] = useState<TargetKind>('line')
  const [target, setTarget] = useState('')
  const [line, setLine] = useState('')
  const [date, setDate] = useState(() => serviceDate.format(new Date()))
  const catalogKey = JSON.stringify([kind, line, date])
  const loadTargets = useCallback(async (signal: AbortSignal) => {
    const entries = await listTargets(signal)
    return { key: catalogKey, entries }

    async function listTargets(signal: AbortSignal) {
      if (kind === 'line') return (await api.lines(signal)).map(item => ({ id: item.id, name: item.name }))
      if (kind === 'stop') return (await api.stops(signal)).map(item => ({ id: item.id, name: item.name }))
      if (!line || !date) return []
      return (await api.lineTrips(line, date, signal)).trips.map(trip => ({
        id: trip.dated_trip_id,
        name: trip.stop_times.map(stop => stop.name).filter((_, index, stops) => index === 0 || index === stops.length - 1).join(' → ')
          + (trip.stop_times[0] ? ' · ' + dates.format(new Date(trip.stop_times[0].expected_at)) : ''),
      }))
    }
  }, [catalogKey, kind, line, date])
  const targets = useRequest(loadTargets)
  const currentTargets = targets.result.state === 'ready' && targets.result.data.key === catalogKey
    ? targets.result.data.entries : []
  const lines = useRequest(api.lines)
  const runSubscriptionRequest = useCallback(async (
    action: (signal: AbortSignal) => Promise<void>, onError: () => void,
  ) => {
    const session = subscriptionSession.current?.signal
    if (!session || session.aborted || subscriptionRequest.current) return
    const signal = AbortSignal.any([session, AbortSignal.timeout(REQUEST_TIMEOUT)])
    subscriptionRequest.current = signal
    try { await action(signal) }
    catch (reason) {
      if (session.aborted) return
      if (reason instanceof InboxUnauthorized) endSession()
      else onError()
    } finally {
      if (subscriptionRequest.current === signal) subscriptionRequest.current = null
    }
  }, [endSession])

  const loadSubscriptions = useCallback(() => runSubscriptionRequest(async signal => {
    setListState('loading')
    const response = await inboxFetch('subscriptions', token, signal)
    const result = await response.json() as Subscription[]
    signal.throwIfAborted()
    setSubscriptions(result)
    setListState('ready')
  }, () => setListState('failed')), [runSubscriptionRequest, token])

  useEffect(() => {
    const session = new AbortController()
    subscriptionSession.current = session
    void loadSubscriptions()
    return () => {
      session.abort()
      subscriptionRequest.current = null
    }
  }, [loadSubscriptions])

  const subscriptionDisabled = subscriptions === null || listState === 'loading' || subscriptionBusy

  function mutateSubscription(action: (signal: AbortSignal) => Promise<void>) {
    if (subscriptionDisabled) return
    void runSubscriptionRequest(async signal => {
      setSubscriptionBusy(true)
      setSubscriptionError('')
      try { await action(signal) }
      finally { setSubscriptionBusy(false) }
    }, () => setSubscriptionError('Não foi possível guardar a alteração. Tenta novamente.'))
  }

  function subscribe(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const id = target.trim()
    if (!currentTargets.some(entry => entry.id === id)) return
    mutateSubscription(async signal => {
      const response = await inboxFetch('subscriptions', token, signal, {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ target_kind: kind, target_id: id }),
      })
      const subscription = await response.json() as Subscription
      signal.throwIfAborted()
      setSubscriptions(previous => [...(previous ?? []).filter(item => item.id !== subscription.id), subscription])
      setTarget('')
    })
  }

  return <>
    <section aria-labelledby="subscriptions-title">
      <h2 id="subscriptions-title">Subscrições</h2>
      <form className="auth-form" onSubmit={subscribe}>
        <label htmlFor="subscription-kind">Tipo</label>
        <select id="subscription-kind" value={kind} onChange={event => {
          setKind(event.target.value as TargetKind); setTarget('')
        }}>{Object.entries(kinds).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
        {kind === 'trip' && <>
          <label htmlFor="subscription-line">Linha da viagem</label>
          <select id="subscription-line" value={line} onChange={event => { setLine(event.target.value); setTarget('') }}>
            <option value="">Escolhe uma linha</option>
            {lines.result.state === 'ready' && lines.result.data.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
          </select>
          <label htmlFor="subscription-date">Data de serviço</label>
          <input id="subscription-date" type="date" value={date} onChange={event => { setDate(event.target.value); setTarget('') }} />
        </>}
        {targets.result.state === 'error' && <p role="alert">{targets.result.message} <button type="button" onClick={targets.retry}>Tentar novamente</button></p>}
        <label htmlFor="subscription-target">{kinds[kind]}</label>
        <select id="subscription-target" required value={target} onChange={event => setTarget(event.target.value)}>
          <option value="">Escolhe uma opção</option>
          {currentTargets.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
        </select>
        <button type="submit" disabled={subscriptionDisabled || !target.trim()}>Subscrever</button>
      </form>
      {listState === 'loading' && <p role="status">A carregar subscrições…</p>}
      {listState === 'failed' && <p role="alert">Não foi possível carregar as subscrições.{' '}
        <button type="button" disabled={subscriptionBusy} onClick={() => void loadSubscriptions()}>Voltar a carregar subscrições</button>
      </p>}
      {listState === 'ready' && <button type="button" disabled={subscriptionBusy}
        onClick={() => void loadSubscriptions()}>Atualizar subscrições</button>}
      {subscriptionError && <p role="alert">{subscriptionError}</p>}
      {listState === 'ready' && subscriptions?.length === 0 && <p>Ainda não tens subscrições.</p>}
      <ul>{subscriptions?.map(item => <li key={item.id}>{kinds[item.target_kind]} {item.target_id}{' '}
        <button type="button" disabled={subscriptionDisabled} aria-label={'Cancelar subscrição de ' + kinds[item.target_kind] + ' ' + item.target_id}
          onClick={() => mutateSubscription(async signal => {
            await inboxFetch('subscriptions/' + encodeURIComponent(item.id), token, signal, { method: 'DELETE' })
            signal.throwIfAborted()
            setSubscriptions(previous => previous?.filter(current => current.id !== item.id) ?? null)
          })}>Cancelar</button>
      </li>)}</ul>
    </section>
  </>
}
