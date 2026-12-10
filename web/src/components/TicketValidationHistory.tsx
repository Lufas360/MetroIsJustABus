
import { useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { ApiRequestError } from '../api/client'
import { loadTicketValidations, type ValidationItem } from '../api/ticketValidations'

const reasons: Record<string, string> = {
  expired: 'Bilhete expirado', used: 'Bilhete já usado', voided: 'Bilhete anulado',
  invalid: 'Código inválido', unknown: 'Bilhete desconhecido',
}

function lisbonTime(value: string) {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}:\d{2}:\d{2})(?:\.\d+)?(Z|[+-]\d{2}:\d{2})$/.exec(value)
  if (!match) return value
  const [, year, month, day, time, offset] = match
  return day + '/' + month + '/' + year + ' ' + time + ' UTC' + (offset === 'Z' ? '+00:00' : offset)
}

export default function TicketValidationHistory({ ticketId, token, returnTo, onSignIn }: {
  ticketId: string; token: string; returnTo: string; onSignIn?: () => void
}) {
  const [items, setItems] = useState<ValidationItem[]>([])
  const [cursor, setCursor] = useState<string>()
  const [state, setState] = useState<'idle' | 'loading' | 'ready' | 'error' | 'unavailable' | 'expired'>('idle')
  const active = useRef<AbortController | null>(null)
  const seenCursors = useRef(new Set<string>())
  useEffect(() => () => active.current?.abort(), [])

  async function load() {
    if (active.current) return
    const controller = new AbortController()
    active.current = controller
    setState('loading')
    try {
      const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(10_000)])
      const page = await loadTicketValidations(ticketId, token, signal, cursor)
      signal.throwIfAborted()
      if (page.next_cursor && seenCursors.current.has(page.next_cursor)) throw new Error('Repeated validation cursor')
      if (page.next_cursor) seenCursors.current.add(page.next_cursor)
      setItems(previous => [...new Map([...previous, ...page.items].map(item => [item.id, item])).values()])
      setCursor(page.next_cursor ?? undefined)
      setState('ready')
    } catch (error) {
      if (controller.signal.aborted) return
      if (error instanceof ApiRequestError && (error.status === 401 || error.status === 404)) {
        setItems([])
        setCursor(undefined)
        setState(error.status === 401 ? 'expired' : 'unavailable')
      } else setState('error')
    } finally { if (active.current === controller) active.current = null }
  }

  return <section aria-label="Histórico de validações">
    <h2>Histórico de validações</h2>
    {items.length > 0 && <ul aria-label="Validações do bilhete">{items.map(item => <li key={item.id}>
      <time dateTime={item.occurred_at_local}>{lisbonTime(item.occurred_at_local)}</time>
      {' · '}{item.bus_id}{' · '}{item.outcome === 'accepted' ? 'Aceite' : 'Recusada'}
      {item.reason && <span>{' · '}{reasons[item.reason] ?? item.reason}</span>}
    </li>)}</ul>}
    {state === 'idle' && <button type="button" onClick={() => void load()}>Consultar validações</button>}
    {state === 'loading' && <p role="status">A carregar validações…</p>}
    {state === 'ready' && !items.length && <p>Este bilhete ainda não tem validações.</p>}
    {state === 'ready' && cursor && <button type="button" onClick={() => void load()}>Carregar mais validações</button>}
    {state === 'error' && <p role="alert">Não foi possível carregar as validações. <button type="button" onClick={() => void load()}>Tentar novamente</button></p>}
    {state === 'unavailable' && <p>Bilhete indisponível.</p>}
    {state === 'expired' && <p>A sessão terminou. <Link to="/login" state={{ returnTo }} onClick={onSignIn}>Iniciar sessão</Link></p>}
  </section>
}
