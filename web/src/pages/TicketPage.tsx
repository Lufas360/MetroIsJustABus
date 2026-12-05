import { Link, Navigate } from 'react-router-dom'
import { useAuth } from '../auth/context'
import { useCallback, useEffect, useState } from 'react'
import { useRequest } from '../api/useRequest'
import RequestFailure from '../components/RequestFailure'
import TicketQr from '../components/TicketQr'

const methods = {
  approve: { name: 'Aprovação imediata', card: '4242424242424242' },
  decline: { name: 'Pagamento recusado', card: '4000000000000002' },
  slow: { name: 'Aprovação demorada', card: '4000000000003063' },
  timeout: { name: 'Sem resposta', card: '4000000000000119' },
}
type Method = keyof typeof methods
type Intent = { id: string; method: Method }
type Fare = { id: string; price_cents: number; currency: string }
type Ticket = { ticket_id: string; ticket_type_id: string; issued_at: string }
type Order = { state: 'pending' | 'paid' | 'issued' | 'failed'; failure_reason: string | null }

function restore(key: string): Intent | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(key) ?? 'null')
    return typeof value?.id === 'string' && Object.hasOwn(methods, value.method) ? value : null
  } catch { return null }
}

const date = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', dateStyle: 'medium', timeStyle: 'short' })
const ticketsPerPage = 3

export function PassengerTickets() {
  const { state, logout } = useAuth()
  if (state.status === 'restoring') return <p className="content-page" role="status">A confirmar a sessão…</p>
  if (state.status !== 'authenticated') return <Navigate to="/login" state={{ returnTo: '/tickets' }} replace />
  if (state.user.role !== 'passenger') return <section className="content-page">
    <header className="page-intro"><h1>Bilhetes</h1></header>
    <p>A carteira está disponível para contas de passageiro.</p>
    <Link to="/account">Voltar à conta</Link>
  </section>
  return <TicketPage key={state.user.id} owner={state.user.id} token={state.token} onSessionExpired={logout} />
}

export default function TicketPage({ token, owner, onSessionExpired }: { token: string; owner: string; onSessionExpired: () => void }) {
  const key = 'metro.purchase.' + owner
  const [intent, setIntent] = useState(() => restore(key))
  const [method, setMethod] = useState<Method>('approve')
  const [notice, setNotice] = useState('')
  const [attempt, setAttempt] = useState(0)
  const [walletPage, setWalletPage] = useState(0)
  const [openQr, setOpenQr] = useState<string | null>(null)
  const loadFares = useCallback(async (signal: AbortSignal): Promise<Fare[]> => {
    const response = await fetch('/api/v1/ticket-types', { signal })
    if (!response.ok) throw new Error()
    return response.json()
  }, [])
  const loadTickets = useCallback(async (signal: AbortSignal): Promise<Ticket[]> => {
    const response = await fetch('/api/v1/tickets?limit=100', { headers: { Authorization: 'Bearer ' + token }, cache: 'no-store', signal })
    if (!response.ok) throw new Error()
    return response.json()
  }, [token])
  const fares = useRequest(loadFares)
  const wallet = useRequest(loadTickets)
  const refreshWallet = wallet.retry
  const fare = fares.result.state === 'ready' && fares.result.data.find(item => item.id === 'single-ride')
  const price = fare ? new Intl.NumberFormat('pt-PT', { style: 'currency', currency: fare.currency }).format(fare.price_cents / 100) : null
  const tickets = wallet.result.state === 'ready' ? wallet.result.data : []
  const pageCount = Math.ceil(tickets.length / ticketsPerPage)
  const page = Math.min(walletPage, Math.max(0, pageCount - 1))
  const visibleTickets = tickets.slice(page * ticketsPerPage, (page + 1) * ticketsPerPage)

  useEffect(() => {
    if (!intent) return
    const purchase = intent
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout>
    async function check() {
      const headers = { Authorization: 'Bearer ' + token }
      const signal = () => AbortSignal.any([controller.signal, AbortSignal.timeout(12000)])
      try {
        let response = await fetch('/api/v1/orders/' + encodeURIComponent(purchase.id), { headers, cache: 'no-store', signal: signal() })
        if (response.status === 404) {
          response = await fetch('/api/v1/orders', {
            method: 'POST', headers: { ...headers, 'Content-Type': 'application/json', 'Idempotency-Key': purchase.id },
            body: JSON.stringify({ ticket_type_id: 'single-ride', card_number: methods[purchase.method].card }), signal: signal(),
          })
        }
        if (!response.ok && response.status !== 402) throw new Error()
        const order: Order = await response.json()
        if (controller.signal.aborted) return
        if (order.state === 'pending' || order.state === 'paid') {
          setNotice(order.state === 'paid' ? 'Pagamento aceite. A emitir bilhete…' : 'A aguardar confirmação do pagamento…')
          timer = setTimeout(check, 4000)
          return
        }
        if (order.state !== 'issued' && order.state !== 'failed') throw new Error()
        sessionStorage.removeItem(key)
        setIntent(null)
        setNotice(order.state === 'issued' ? 'Bilhete emitido.' : order.failure_reason === 'card_declined' ? 'Pagamento recusado.' : 'Pagamento sem confirmação. A compra terminou.')
        if (order.state === 'issued') {
          setOpenQr(null)
          setWalletPage(0)
          refreshWallet()
        }
      } catch {
        if (!controller.signal.aborted) setNotice('Não foi possível confirmar a compra. Consulta novamente o estado.')
      }
    }
    void check()
    return () => { controller.abort(); clearTimeout(timer) }
  }, [intent, key, token, attempt, refreshWallet])

  function changePage(nextPage: number) {
    setOpenQr(null)
    setWalletPage(nextPage)
  }

  function buy() {
    const purchase = restore(key) ?? { id: crypto.randomUUID(), method }
    sessionStorage.setItem(key, JSON.stringify(purchase))
    setIntent(purchase)
    setNotice('A confirmar compra…')
  }

  return <section className="content-page ticket-page"><header className="page-intro"><h1>Bilhetes</h1></header>
    <div className="ticket-layout"><section className="ticket-checkout">
      <header className="fare-face"><div><h2>Viagem simples</h2><p>Qualquer destino · Transbordos incluídos</p></div>
        {price && <strong className="fare-price">{price}</strong>}
        <p className="fare-validity"><strong>60 min</strong> após a primeira validação</p></header>
      {fares.result.state === 'error' && <RequestFailure message={fares.result.message} retry={fares.retry} />}
      {fares.result.state === 'loading' && <p role="status">A carregar preço…</p>}
      {fares.result.state === 'ready' && !fare && <p>Venda indisponível.</p>}
      {fare && <div className="ticket-payment"><div><label htmlFor="mock-method">Pagamento de demonstração</label>
        <select id="mock-method" value={intent?.method ?? method} disabled={!!intent} onChange={event => setMethod(event.target.value as Method)}>
          {Object.entries(methods).map(([id, value]) => <option key={id} value={id}>{value.name}</option>)}
        </select></div>
        <button className="room-action" disabled={!!intent} onClick={buy}>Comprar bilhete</button></div>}
      {notice && <p role="status">{notice}</p>}
      {intent && <button onClick={() => setAttempt(value => value + 1)}>Consultar estado</button>}
    </section><section className="ticket-wallet"><h2>Os meus bilhetes</h2>
      {wallet.result.state === 'loading' && <p role="status">A carregar bilhetes…</p>}
      {wallet.result.state === 'error' && <RequestFailure message={wallet.result.message} retry={wallet.retry} />}
      {wallet.result.state === 'ready' && (tickets.length ? <><ul className="wallet-list">{visibleTickets.map(ticket => {
        const expanded = openQr === ticket.ticket_id
        const panelId = 'ticket-qr-' + ticket.ticket_id
        const referenceId = panelId + '-ref'
        return <li key={ticket.ticket_id}>
          <strong>{ticket.ticket_type_id === 'single-ride' ? 'Viagem simples' : ticket.ticket_type_id}</strong>
          <div>Emitido em {date.format(new Date(ticket.issued_at))}</div>
          <small id={referenceId}>Ref. {ticket.ticket_id}</small>
          <button type="button" className="wallet-qr-toggle" aria-expanded={expanded}
            aria-controls={expanded ? panelId : undefined} aria-describedby={referenceId}
            onClick={() => setOpenQr(expanded ? null : ticket.ticket_id)}>
            {expanded ? 'Ocultar QR' : 'Mostrar QR'}
          </button>
          {expanded && <div id={panelId} className="wallet-qr-panel">
            <TicketQr ticketId={ticket.ticket_id} token={token} onSessionExpired={onSessionExpired} />
          </div>}
        </li>
      })}</ul>
        {pageCount > 1 && <div className="wallet-pagination" role="group" aria-label="Páginas dos bilhetes">
          <button type="button" disabled={page === 0} onClick={() => changePage(page - 1)}>Anterior</button>
          <span role="status">{page + 1} de {pageCount}</span>
          <button type="button" disabled={page + 1 === pageCount} onClick={() => changePage(page + 1)}>Seguinte</button>
        </div>}</> : <p>Ainda não tens bilhetes.</p>)}
    </section></div></section>
}
