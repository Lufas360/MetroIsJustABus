import { Link, Navigate, useParams } from 'react-router-dom'
import { useAuth } from '../auth/context'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useRequest } from '../api/useRequest'
import RequestFailure from '../components/RequestFailure'
import TicketValidationHistory from '../components/TicketValidationHistory'
import TicketQrCode from '../components/TicketQrCode'

const methods = {
  approve: { name: 'Aprovação imediata', card: '4242424242424242' },
  decline: { name: 'Pagamento recusado', card: '4000000000000002' },
  slow: { name: 'Aprovação demorada', card: '4000000000003063' },
  lost: { name: 'Resposta perdida (reconciliação)', card: '4000000000009995' },
  timeout: { name: 'Sem resposta', card: '4000000000000119' },
}
type Method = keyof typeof methods
const products = {
  'single-ride': { name: 'Viagem simples', kind: 'single_ride' },
  '3-day-pass': { name: 'Passe de 3 dias', kind: 'pass_days' },
  'monthly-pass': { name: 'Passe mensal', kind: 'pass_monthly' },
}
type ProductId = keyof typeof products
type Intent = { id: string; method: Method; product: ProductId }
type Fare = { id: string; kind?: string; price_cents: number; currency: string }
type Renewal = {
  enabled: boolean
  status: 'active' | 'grace' | 'expired'
  attempt: number
  next_attempt_at: string | null
  grace_ends_at: string | null
  last_failure?: 'declined' | 'unknown'
}
type Ticket = { ticket_id: string; ticket_type_id: string; issued_at: string; valid_until?: string; renewal?: Renewal }
type Cancellation = { id: string; confirmed: boolean }

function isProduct(id: unknown): id is ProductId {
  return typeof id === 'string' && Object.hasOwn(products, id)
}

function isSupportedFare(fare: Fare) {
  return isProduct(fare.id) && (fare.kind === products[fare.id].kind || (fare.id === 'single-ride' && fare.kind == null))
}
type Order = { state: 'pending' | 'paid' | 'issued' | 'failed'; failure_reason: string | null; ticket_id?: string | null }

function restore(key: string): Intent | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(key) ?? 'null')
    if (typeof value?.id !== 'string' || !Object.hasOwn(methods, value.method)) return null
    const product = value.product === undefined ? 'single-ride' : value.product
    return isProduct(product) ? { id: value.id, method: value.method, product } : null
  } catch { return null }
}

const date = new Intl.DateTimeFormat('pt-PT', { timeZone: 'Europe/Lisbon', dateStyle: 'medium', timeStyle: 'short' })
const ticketsPerPage = 3

export function PassengerTickets() {
  return <PassengerFare />
}

export function PassengerWallet() {
  const { ticketId } = useParams()
  return <PassengerFare wallet ticketId={ticketId} />
}

function PassengerFare({ wallet, ticketId }: { wallet?: boolean; ticketId?: string }) {
  const { state, logout } = useAuth()
  const returnTo = wallet ? walletPath(ticketId) : '/tickets'
  if (state.status === 'restoring') return <p className="content-page" role="status">A confirmar a sessão…</p>
  if (state.status !== 'authenticated') return <Navigate to="/login" state={{ returnTo }} replace />
  if (state.user.role !== 'passenger') return <section className="content-page">
    <header className="page-intro"><h1>Bilhetes</h1></header>
    <p>A carteira está disponível para contas de passageiro.</p>
    <Link to="/account">Voltar à conta</Link>
  </section>
  const props = { owner: state.user.id, token: state.token }
  return wallet ? <WalletPage {...props} ticketId={ticketId} onSignIn={logout} /> : <TicketPage {...props} />
}

export default function TicketPage(props: { token: string; owner: string }) {
  return <TicketSession key={JSON.stringify([props.owner, props.token])} {...props} />
}

function walletPath(ticketId?: string) {
  return ticketId ? '/wallet/' + encodeURIComponent(ticketId) : '/wallet'
}

function TicketSession({ token, owner }: { token: string; owner: string }) {
  const key = 'metro.purchase.' + owner
  const [intent, setIntent] = useState(() => restore(key))
  const [method, setMethod] = useState<Method>('approve')
  const [product, setProduct] = useState<ProductId>('single-ride')
  const buying = useRef(false)
  const checking = useRef(false)
  const [issuedTicket, setIssuedTicket] = useState<string>()
  const [notice, setNotice] = useState('')
  const [storageError, setStorageError] = useState(false)
  const [attempt, setAttempt] = useState(0)
  const loadFares = useCallback(async (signal: AbortSignal): Promise<Fare[]> => {
    const response = await fetch('/api/v1/ticket-types', { signal })
    if (!response.ok) throw new Error()
    return response.json()
  }, [])
  const fares = useRequest(loadFares)
  const options = fares.result.state === 'ready' ? fares.result.data.filter(isSupportedFare) : []
  const selected = intent?.product ?? (options.find(item => item.id === product)?.id ?? options[0]?.id)
  const fare = options.find(item => item.id === selected)
  const displayedProduct = isProduct(selected) ? selected : 'single-ride'
  const price = fare ? new Intl.NumberFormat('pt-PT', { style: 'currency', currency: fare.currency }).format(fare.price_cents / 100) : null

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
        if (controller.signal.aborted) return
        if (response.status === 404) {
          response = await fetch('/api/v1/orders', {
            method: 'POST', headers: { ...headers, 'Content-Type': 'application/json', 'Idempotency-Key': purchase.id },
            body: JSON.stringify({ ticket_type_id: purchase.product, card_number: methods[purchase.method].card }), signal: signal(),
          })
        }
        if (!response.ok && response.status !== 402) throw new Error()
        const order: Order = await response.json()
        if (controller.signal.aborted) return
        if (order.state === 'pending' || order.state === 'paid') {
          setNotice(order.state === 'paid' ? 'Pagamento aceite. A emitir bilhete…' : 'A aguardar confirmação do pagamento…')
          timer = setTimeout(checkOnce, 4000)
          return
        }
        if (order.state !== 'issued' && order.state !== 'failed') throw new Error()
        sessionStorage.removeItem(key)
        buying.current = false
        setIntent(null)
        setNotice(order.state === 'issued' ? 'Bilhete emitido.' : order.failure_reason === 'card_declined' ? 'Pagamento recusado.' : 'Pagamento sem confirmação. A compra terminou.')
        setIssuedTicket(order.state === 'issued' ? order.ticket_id ?? undefined : undefined)
      } catch {
        if (!controller.signal.aborted) setNotice('Não foi possível confirmar a compra. Consulta novamente o estado.')
      } finally {
        if (!controller.signal.aborted) checking.current = false
      }
    }
    function checkOnce() {
      checking.current = true
      void check()
    }
    checkOnce()
    return () => { controller.abort(); clearTimeout(timer); checking.current = false }
  }, [intent, key, token, attempt])

  function buy() {
    if (buying.current || intent || !fare || !isProduct(fare.id)) return
    buying.current = true
    const purchase = restore(key) ?? { id: crypto.randomUUID(), method, product: fare.id }
    try {
      sessionStorage.setItem(key, JSON.stringify(purchase))
    } catch {
      buying.current = false
      setStorageError(true)
      return
    }
    setStorageError(false)
    setIssuedTicket(undefined)
    setIntent(purchase)
    setNotice('A confirmar compra…')
  }

  return <section className="content-page ticket-page"><header className="page-intro"><h1>Bilhetes</h1><Link to="/wallet">Os meus bilhetes</Link></header>
    <div className="ticket-layout"><section className="ticket-checkout">
      <header className="fare-face"><div><h2>{products[displayedProduct].name}</h2>
        {displayedProduct === 'single-ride' && <p>Qualquer destino · Transbordos incluídos</p>}
        {displayedProduct === 'monthly-pass' && <p>Renovação automática mensal</p>}</div>
        {price && <strong className="fare-price">{price}</strong>}
        {displayedProduct === 'single-ride' && <p className="fare-validity"><strong>60 min</strong> após a primeira validação</p>}</header>
      {fares.result.state === 'error' && <RequestFailure message={fares.result.message} retry={fares.retry} />}
      {fares.result.state === 'loading' && <p role="status">A carregar preço…</p>}
      {fares.result.state === 'ready' && !fare && <p>Venda indisponível.</p>}
      {fare && <div className="ticket-payment">
        {options.length > 1 && <div><label htmlFor="fare-product">Produto</label>
          <select id="fare-product" value={displayedProduct} disabled={!!intent} onChange={event => {
            if (isProduct(event.target.value)) setProduct(event.target.value)
          }}>
            {options.map(item => isProduct(item.id) && <option key={item.id} value={item.id}>{products[item.id].name}</option>)}
          </select></div>}
        <div><label htmlFor="mock-method">Pagamento de demonstração</label>
        <select id="mock-method" value={intent?.method ?? method} disabled={!!intent} onChange={event => setMethod(event.target.value as Method)}>
          {Object.entries(methods).map(([id, value]) => <option key={id} value={id}>{value.name}</option>)}
        </select></div>
        <button className="room-action" disabled={!!intent} onClick={buy}>Comprar bilhete</button></div>}
      {storageError && <p role="alert">Não foi possível guardar a compra neste navegador. Tenta novamente.</p>}
      {notice && <p role="status">{notice}</p>}
      {issuedTicket && <Link to={walletPath(issuedTicket)}>Ver bilhete comprado</Link>}
      {intent && <button onClick={() => { if (!checking.current) setAttempt(value => value + 1) }}>Consultar estado</button>}
    </section></div></section>
}

export function WalletPage(props: { token: string; owner: string; ticketId?: string; onSignIn?: () => void }) {
  return <WalletSession key={JSON.stringify([props.owner, props.token])} {...props} />
}

function WalletSession({ token, ticketId, onSignIn }: { token: string; ticketId?: string; onSignIn?: () => void }) {
  const [walletPage, setWalletPage] = useState(0)
  const [openQrId, setOpenQrId] = useState<string | null>(ticketId ?? null)
  const [cancelNotice, setCancelNotice] = useState('')
  const [unresolved, setUnresolved] = useState<Cancellation | null>(null)
  const [working, setWorking] = useState(false)
  const [reconciledTickets, setReconciledTickets] = useState<Ticket[] | null>(null)
  const cancellation = useRef<AbortController | null>(null)
  useEffect(() => () => cancellation.current?.abort(), [])
  const loadTickets = useCallback(async (signal: AbortSignal): Promise<Ticket[]> => {
    const response = await fetch('/api/v1/tickets?limit=100', { headers: { Authorization: 'Bearer ' + token }, cache: 'no-store', signal })
    if (!response.ok) throw new Error()
    return response.json()
  }, [token])
  const wallet = useRequest(loadTickets)
  const tickets = reconciledTickets ?? (wallet.result.state === 'ready' ? wallet.result.data : [])
  const pageCount = Math.ceil(tickets.length / ticketsPerPage)
  const page = Math.min(walletPage, Math.max(0, pageCount - 1))
  const selectedTicket = ticketId ? tickets.find(ticket => ticket.ticket_id === ticketId) : undefined
  const visibleTickets = ticketId
    ? selectedTicket ? [selectedTicket] : []
    : tickets.slice(page * ticketsPerPage, (page + 1) * ticketsPerPage)

  async function reconcile(action: Cancellation, sendDelete: boolean) {
    if (cancellation.current) return
    const controller = new AbortController()
    cancellation.current = controller
    const signal = () => AbortSignal.any([controller.signal, AbortSignal.timeout(10000)])
    setWorking(true)
    setCancelNotice(sendDelete ? 'A cancelar renovação…' : 'A consultar renovação…')
    let confirmed = action.confirmed
    try {
      if (sendDelete) {
        try {
          const response = await fetch('/api/v1/tickets/' + encodeURIComponent(action.id) + '/renewal', {
            method: 'DELETE', headers: { Authorization: 'Bearer ' + token }, signal: signal(),
          })
          confirmed = response.status === 204
        } catch { /* A missing answer leaves the outcome uncertain until the wallet is read. */ }
      }
      if (controller.signal.aborted) return
      const updated = await loadTickets(signal())
      if (controller.signal.aborted) return
      setReconciledTickets(updated)
      setUnresolved(null)
      const renewal = updated.find(ticket => ticket.ticket_id === action.id)?.renewal
      setCancelNotice(renewal?.enabled
        ? 'A renovação continua ativa. Podes tentar novamente.'
        : renewal ? 'Renovação cancelada. Consulta a validade na carteira.' : 'Carteira atualizada.')
    } catch {
      if (controller.signal.aborted) return
      setUnresolved({ id: action.id, confirmed })
      setCancelNotice(confirmed
        ? 'Renovação cancelada. Não foi possível atualizar a carteira.'
        : 'Não foi possível confirmar o cancelamento. Consulta a renovação.')
    } finally {
      if (!controller.signal.aborted) {
        cancellation.current = null
        setWorking(false)
      }
    }
  }

  return <section className="content-page ticket-page">
    <header className="page-intro"><h1>{ticketId ? 'Bilhete' : 'Os meus bilhetes'}</h1>
      <Link to={ticketId ? '/wallet' : '/tickets'}>{ticketId ? 'Os meus bilhetes' : 'Comprar bilhetes'}</Link>
    </header>
    <section className="ticket-wallet" aria-label="Carteira">
      {wallet.result.state === 'loading' && <p role="status">A carregar bilhetes…</p>}
      {wallet.result.state === 'error' && <RequestFailure message={wallet.result.message} retry={wallet.retry} />}
      {cancelNotice && <p role="status">{cancelNotice}</p>}
      {unresolved && <button disabled={working} onClick={() => void reconcile(unresolved, false)}>Consultar renovação</button>}
      {(reconciledTickets || wallet.result.state === 'ready') && (visibleTickets.length ? <><ul className="wallet-list">{visibleTickets.map(ticket =>
        <li key={ticket.ticket_id}><strong>{isProduct(ticket.ticket_type_id) ? products[ticket.ticket_type_id].name : ticket.ticket_type_id}</strong>
          <div>Emitido em {date.format(new Date(ticket.issued_at))}</div>{ticket.valid_until && <div>Válido até <time dateTime={ticket.valid_until}>{date.format(new Date(ticket.valid_until))}</time></div>}
          {ticket.renewal && <div>{ticket.renewal.status === 'expired' ? 'Passe expirado' : !ticket.renewal.enabled
            ? 'Renovação desativada' : ticket.renewal.status === 'grace' ? 'Renovação em período de tolerância' : 'Renovação automática ativa'}</div>}
          {ticket.renewal?.enabled && ticket.renewal.next_attempt_at && <div>
            Próxima tentativa: {date.format(new Date(ticket.renewal.next_attempt_at))}
          </div>}
          {ticket.ticket_type_id === 'monthly-pass' && ticket.renewal?.enabled && ticket.renewal.status !== 'expired'
            && <button disabled={working || unresolved?.id === ticket.ticket_id}
              onClick={() => void reconcile({ id: ticket.ticket_id, confirmed: false }, true)}>Cancelar renovação</button>}
          <button type="button" className="wallet-qr-toggle"
            onClick={() => setOpenQrId(current => current === ticket.ticket_id ? null : ticket.ticket_id)}>
            {openQrId === ticket.ticket_id ? 'Ocultar código QR' : 'Mostrar código QR'}
          </button>
          {!ticketId && <Link to={walletPath(ticket.ticket_id)}>Ver detalhes e validações</Link>}
          <small>Ref. {ticket.ticket_id}</small>
          {openQrId === ticket.ticket_id && <TicketQrCode ticketId={ticket.ticket_id} token={token} />}</li>)}</ul>
        {!ticketId && pageCount > 1 && <div className="wallet-pagination" role="group" aria-label="Páginas dos bilhetes">
          <button type="button" disabled={page === 0} onClick={() => setWalletPage(page - 1)}>Anterior</button>
          <span role="status">{page + 1} de {pageCount}</span>
          <button type="button" disabled={page + 1 === pageCount} onClick={() => setWalletPage(page + 1)}>Seguinte</button>
        </div>}</> : <p>{ticketId ? 'Bilhete indisponível.' : 'Ainda não tens bilhetes.'}</p>)}
      {selectedTicket && <TicketValidationHistory key={selectedTicket.ticket_id} ticketId={selectedTicket.ticket_id}
        token={token} returnTo={walletPath(selectedTicket.ticket_id)} onSignIn={onSignIn} />}
    </section></section>
}
