import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { Link } from 'react-router-dom'
import { useAuth } from '../auth/context'
import { inboxFetch, InboxUnauthorized, persistInbox, readInboxStream, recoverInbox, type InboxBatch, type Notice, type Subscription, type TargetKind } from '../api/inbox'

const serviceDate = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit' })
const dates = new Intl.DateTimeFormat('pt-PT', {
  timeZone: 'Europe/Lisbon', dateStyle: 'medium', timeStyle: 'short',
})
const kinds = { line: 'Linha', stop: 'Paragem', trip: 'Viagem' } as const

export default function InboxPage() {
  const { state, logout } = useAuth()
  if (state.status === 'restoring') return <p className="content-page" role="status">A confirmar a sessão…</p>
  return <section className="content-page">
    <header className="page-intro"><h1>Notificações</h1></header>
    {state.status === 'authenticated' && state.user.role === 'passenger'
      ? <PassengerInbox key={state.user.id} token={state.token} owner={state.user.id} expire={logout} />
      : <p>A caixa de notificações é para passageiros. <Link to="/login" state={{ returnTo: '/notifications' }}>Iniciar sessão</Link></p>}
  </section>
}

function PassengerInbox({ token, owner, expire }: { token: string; owner: string; expire: () => void }) {
  const [initialCache] = useState(() => recoverInbox(owner))
  const cache = useRef(initialCache)
  const [items, setItems] = useState(initialCache.items)
  const [subscriptions, setSubscriptions] = useState<Subscription[]>([])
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
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [actionError, setActionError] = useState('')
  const [busy, setBusy] = useState(false)
  const [attempt, setAttempt] = useState(0)
  const lifetime = useRef<AbortController | null>(null)

  useEffect(() => {
    const controller = new AbortController()
    lifetime.current = controller
    const { signal } = controller
    let running = false
    let requested = false
    let reconnect: ReturnType<typeof setTimeout>

    function failed(reason: unknown) {
      if (signal.aborted) return
      if (reason instanceof InboxUnauthorized) expire()
      else setError('Não foi possível atualizar as notificações.')
    }

    async function catchUp() {
      requested = true
      if (running || signal.aborted) return
      running = true
      try {
        while (requested && !signal.aborted) {
          requested = false
          for (;;) {
            const { cursor, owner } = cache.current
            const query: string = cursor ? '?' + new URLSearchParams({ since: cursor }) : ''
            const response = await inboxFetch('notifications' + query, token, AbortSignal.any([signal, AbortSignal.timeout(10000)]))
            const page = await response.json() as InboxBatch
            if (signal.aborted || page.items.length === 0) break
            if (!page.next_since || page.next_since === cursor) throw new Error('Invalid inbox cursor')
            const unique = new Map(cache.current.items.map(item => [item.id, item]))
            for (const item of page.items) {
              const existing = unique.get(item.id)
              unique.set(item.id, { ...item, read_at: item.read_at ?? existing?.read_at ?? null })
            }
            cache.current = { owner, cursor: page.next_since, items: [...unique.values()] }
            persistInbox(cache.current)
            setItems(cache.current.items)
          }
        }
        if (!signal.aborted) setLoading(false)
      } catch (reason) { failed(reason) }
      finally { running = false }
    }

    async function connect() {
      try { await readInboxStream(token, signal, () => { void catchUp() }) }
      catch (reason) {
        if (reason instanceof InboxUnauthorized) { failed(reason); return }
      }
      if (!signal.aborted) {
        void catchUp()
        reconnect = setTimeout(connect, 5000)
      }
    }

    void inboxFetch('subscriptions', token, AbortSignal.any([signal, AbortSignal.timeout(10000)]))
      .then(response => response.json() as Promise<Subscription[]>)
      .then(result => { if (!signal.aborted) setSubscriptions(result) })
      .catch(failed)
    const recovery = setInterval(catchUp, 30000)
    void catchUp()
    void connect()
    return () => { controller.abort(); clearInterval(recovery); clearTimeout(reconnect) }
  }, [token, expire, attempt])

  async function mutate(action: (signal: AbortSignal) => Promise<void>) {
    if (busy || !lifetime.current) return
    const { signal } = lifetime.current
    setBusy(true)
    setActionError('')
    try { await action(AbortSignal.any([signal, AbortSignal.timeout(10000)])) }
    catch (reason) {
      if (!signal.aborted) {
        if (reason instanceof InboxUnauthorized) expire()
        else setActionError('Não foi possível guardar a alteração. Tenta novamente.')
      }
    } finally { if (!signal.aborted) setBusy(false) }
  }

  function subscribe(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const id = target.trim()
    if (!currentTargets.some(entry => entry.id === id)) return
    void mutate(async signal => {
      const response = await inboxFetch('subscriptions', token, signal, {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ target_kind: kind, target_id: id }),
      })
      const subscription = await response.json() as Subscription
      if (signal.aborted) return
      setSubscriptions(previous => [...previous.filter(item => item.id !== subscription.id), subscription])
      setTarget('')
    })
  }

  return <>
    {error && <p role="alert">{error} <button type="button" disabled={busy} onClick={() => {
      setError(''); setAttempt(value => value + 1)
    }}>Tentar novamente</button></p>}
    {actionError && <p role="alert">{actionError}</p>}
    <section aria-labelledby="inbox-title">
      <h2 id="inbox-title">Caixa de entrada</h2>
      {loading ? <p role="status">A carregar notificações…</p> : items.length === 0 && <p>Ainda não tens notificações.</p>}
      <ol aria-label="Notificações recebidas">{[...items].reverse().map(item => <li key={item.id}>
        <h3>{item.title}</h3>
        <p>{item.body}</p>
        <time dateTime={item.created_at}>{dates.format(new Date(item.created_at))}</time>
        {!item.read_at && <button type="button" disabled={busy} onClick={() => void mutate(async signal => {
          const response = await inboxFetch('notifications/' + encodeURIComponent(item.id) + '/read', token, signal, { method: 'POST' })
          const updated = await response.json() as Notice
          if (!signal.aborted) {
            cache.current = { ...cache.current, items: cache.current.items.map(current => current.id === item.id ? updated : current) }
            persistInbox(cache.current)
            setItems(cache.current.items)
          }
        })}>Marcar como lida</button>}
      </li>)}</ol>
    </section>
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
        <button type="submit" disabled={busy || !target.trim()}>Subscrever</button>
      </form>
      {subscriptions.length === 0 && <p>Ainda não tens subscrições.</p>}
      <ul>{subscriptions.map(item => <li key={item.id}>{kinds[item.target_kind]} {item.target_id}{' '}
        <button type="button" disabled={busy} aria-label={'Cancelar subscrição de ' + kinds[item.target_kind] + ' ' + item.target_id}
          onClick={() => void mutate(async signal => {
            await inboxFetch('subscriptions/' + encodeURIComponent(item.id), token, signal, { method: 'DELETE' })
            if (!signal.aborted) setSubscriptions(previous => previous.filter(current => current.id !== item.id))
          })}>Cancelar</button>
      </li>)}</ul>
    </section>
  </>
}
