// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import AuthProvider from '../auth/AuthProvider'
import LoginPage from './LoginPage'
import TicketPage, { PassengerTickets, PassengerWallet, WalletPage } from './TicketPage'

afterEach(() => { cleanup(); sessionStorage.clear(); vi.unstubAllGlobals() })

it('opens a separate wallet and pages through it', async () => {
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    return Response.json(Array.from({ length: 4 }, (_, index) => ({
      ticket_id: 'ticket-' + index, issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride',
    })))
  }))
  render(<MemoryRouter initialEntries={['/tickets']}><Routes>
    <Route path="/tickets" element={<TicketPage token="session" owner="passenger" />} />
    <Route path="/wallet" element={<WalletPage token="session" owner="passenger" />} />
  </Routes></MemoryRouter>)
  await screen.findByRole('button', { name: /Comprar/ })
  expect(screen.queryByText('Ref. ticket-0')).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Os meus bilhetes' }))
  await screen.findByText('Ref. ticket-0')
  expect(screen.queryByText('Ref. ticket-3')).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Seguinte' }))
  expect(screen.getByText('Ref. ticket-3')).toBeTruthy()
  expect(screen.queryByText('Ref. ticket-0')).toBeNull()
  expect(screen.queryByRole('button', { name: /Comprar/ })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Anterior' }))
  expect(screen.getByText('Ref. ticket-0')).toBeTruthy()
})

it('recovers a lost purchase response after reload using the original key', async () => {
  const keys: string[] = []
  vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/tickets?')) return Response.json(keys.length === 2 ? [{ ticket_id: 'ticket-1', issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride' }] : [])
    if (url.includes('/orders/')) return new Response(null, { status: 404 })
    keys.push(new Headers(init.headers).get('Idempotency-Key')!)
    if (keys.length === 1) throw new Error('Connection interrupted')
    return Response.json({ state: 'issued', ticket_id: 'ticket-1' })
  }))
  const open = () => render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  const first = open()
  fireEvent.click(await screen.findByRole('button', { name: /Comprar/ }))
  await screen.findByText(/Não foi possível confirmar/)
  first.unmount()
  open()
  expect((await screen.findByRole('link', { name: 'Ver bilhete comprado' })).getAttribute('href')).toBe('/wallet/ticket-1')
  expect(keys).toHaveLength(2)
  expect(keys[1]).toBe(keys[0])
  expect(sessionStorage.getItem('metro.purchase.passenger')).toBeNull()
})

function openTickets(path = '/tickets') {
  render(<MemoryRouter initialEntries={[path]}><AuthProvider><Routes>
    <Route path="/tickets" element={<PassengerTickets />} />
    <Route path="/wallet" element={<PassengerWallet />} />
    <Route path="/wallet/:ticketId" element={<PassengerWallet />} />
    <Route path="/login" element={<LoginPage />} />
  </Routes></AuthProvider></MemoryRouter>)
}

it('returns a verified passenger to the wallet after sign-in', async () => {
  const request = vi.fn<(url: string, init?: RequestInit) => Promise<Response>>(async (url) => {
    if (url.endsWith('/login')) return Response.json({ access_token: 'fixture-token', expires_in: 3600, token_type: 'Bearer' })
    if (url.endsWith('/me')) return Response.json({ id: 'fixture-owner', email: 'passenger@example.test', role: 'passenger' })
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/tickets?')) return Response.json(Array.from({ length: 100 }, (_, index) => ({
      ticket_id: 'ticket-' + index, issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride',
    })))
    return new Response(null, { status: 404 })
  })
  vi.stubGlobal('fetch', request)
  openTickets('/wallet/ticket-99')
  await screen.findByRole('heading', { name: 'Aceder aos bilhetes' })
  expect(request).not.toHaveBeenCalled()
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'passenger@example.test' } })
  fireEvent.change(screen.getByLabelText('Palavra-passe'), { target: { value: 'fixture-password' } })
  fireEvent.click(screen.getByRole('button', { name: 'Entrar' }))
  await screen.findByText('Ref. ticket-99')
  expect(screen.queryByText('Ref. ticket-0')).toBeNull()
  const wallet = request.mock.calls.find(([url]) => url.includes('/tickets?'))
  expect(new Headers(wallet?.[1]?.headers).get('Authorization')).toBe('Bearer fixture-token')
})

it('keeps the wallet unavailable to a verified operator', async () => {
  sessionStorage.setItem('metro.passenger.session.v1', JSON.stringify({ token: 'fixture-token', expiresAt: Date.now() + 60_000 }))
  const request = vi.fn(async () => Response.json({ id: 'fixture-owner', email: 'operator@example.test', role: 'operator' }))
  vi.stubGlobal('fetch', request)
  openTickets()
  await screen.findByText('A carteira está disponível para contas de passageiro.')
  expect(request).toHaveBeenCalledTimes(1)
})

it('withholds order requests when storage fails and allows a later purchase', async () => {
  const request = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/tickets?')) return Response.json([])
    return init?.method === 'POST' ? Response.json({ state: 'failed', failure_reason: 'card_declined' }, { status: 402 }) : new Response(null, { status: 404 })
  })
  vi.stubGlobal('fetch', request)
  const storage = vi.spyOn(Storage.prototype, 'setItem').mockImplementationOnce(() => {
    throw new DOMException('Storage unavailable', 'QuotaExceededError')
  })
  try {
    render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
    const purchase = await screen.findByRole('button', { name: /Comprar/ })
    fireEvent.click(purchase)
    expect((await screen.findByRole('alert')).textContent).toMatch(/guardar a compra/)
    expect(request.mock.calls.filter(([url]) => url.includes('/orders'))).toHaveLength(0)
    fireEvent.click(purchase)
    await screen.findByText('Pagamento recusado.')
    expect(request.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1)
  } finally { storage.mockRestore() }
})

it('recovers a recorded order after reload without another purchase request', async () => {
  let key: string | null = null
  let lookups = 0
  let issued = false
  const request = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/tickets?')) return Response.json(issued ? [{ ticket_id: 'ticket-1', issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride' }] : [])
    if (init?.method === 'POST') {
      key = new Headers(init.headers).get('Idempotency-Key')
      throw new Error('Response lost after the producer recorded the order')
    }
    if (!key) return new Response(null, { status: 404 })
    expect(url).toBe('/api/v1/orders/' + key)
    const state = ['pending', 'paid', 'issued'][lookups++]
    issued = state === 'issued'
    return Response.json({ state, ticket_id: issued ? 'ticket-1' : null })
  })
  vi.stubGlobal('fetch', request)
  const first = render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  fireEvent.click(await screen.findByRole('button', { name: /Comprar/ }))
  await screen.findByText(/Não foi possível confirmar/)
  first.unmount()
  render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  await screen.findByText(/A aguardar confirmação/)
  fireEvent.click(screen.getByRole('button', { name: 'Consultar estado' }))
  await screen.findByText(/Pagamento aceite/)
  fireEvent.click(screen.getByRole('button', { name: 'Consultar estado' }))
  expect((await screen.findByRole('link', { name: 'Ver bilhete comprado' })).getAttribute('href')).toBe('/wallet/ticket-1')
  expect(screen.queryByText('Ref. ticket-1')).toBeNull()
  expect(request.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1)
  expect(lookups).toBe(3)
  expect(sessionStorage.getItem('metro.purchase.passenger')).toBeNull()
})

it('recovers the original monthly fare after a lost response and reload', async () => {
  const submitted: { key: string | null; fare: string }[] = []
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([
      { id: 'single-ride', currency: 'EUR', price_cents: 150 },
      { id: 'monthly-pass', kind: 'pass_monthly', currency: 'EUR', price_cents: 3000 },
    ])
    if (url.includes('/tickets?')) return Response.json([])
    if (url.includes('/orders/')) return new Response(null, { status: 404 })
    submitted.push({ key: new Headers(init?.headers).get('Idempotency-Key'),
      fare: JSON.parse(String(init?.body)).ticket_type_id })
    if (submitted.length === 1) throw new TypeError('response lost')
    return Response.json({ state: 'issued', ticket_id: 'ticket-1' })
  }))
  const first = render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  fireEvent.change(await screen.findByLabelText('Produto'), { target: { value: 'monthly-pass' } })
  expect(screen.getByText(/30,00/)).toBeTruthy()
  const buy = screen.getByRole('button', { name: /Comprar/ })
  fireEvent.click(buy)
  fireEvent.click(buy)
  await screen.findByText(/Não foi possível confirmar a compra/)
  expect(submitted).toHaveLength(1)
  first.unmount()
  render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  await screen.findByText('Bilhete emitido.')
  expect(submitted).toEqual([
    { key: submitted[0].key, fare: 'monthly-pass' },
    { key: submitted[0].key, fare: 'monthly-pass' },
  ])
})

it.each([false, true])('reconciles an unconfirmed renewal cancellation (extension: %s)', async (extension) => {
  let enabled = true
  let deletes = 0
  let failRefresh = false
  const expires = '2027-01-05T10:00:00Z'
  const extended = '2027-02-05T10:00:00Z'
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([])
    if (init?.method === 'DELETE') {
      deletes++
      enabled = false
      failRefresh = true
      throw new TypeError('response lost')
    }
    if (failRefresh) {
      failRefresh = false
      return new Response(null, { status: 503 })
    }
    return Response.json([{ ticket_id: 'pass', ticket_type_id: 'monthly-pass', issued_at: '2026-12-05T10:00:00Z',
      valid_until: !enabled && extension ? extended : expires,
      renewal: { enabled, status: 'active', attempt: 0, next_attempt_at: null, grace_ends_at: null } }])
  }))
  const first = render(<MemoryRouter><WalletPage token="session" owner="passenger" /></MemoryRouter>)
  fireEvent.click(await screen.findByRole('button', { name: 'Cancelar renovação' }))
  const consult = await screen.findByRole('button', { name: 'Consultar renovação' })
  expect(document.querySelector('time')?.dateTime).toBe(expires)
  fireEvent.click(consult)
  await screen.findByText('Renovação desativada')
  expect(deletes).toBe(1)
  expect(document.querySelector('time')?.dateTime).toBe(extension ? extended : expires)
  first.unmount()
  render(<MemoryRouter><WalletPage token="session" owner="passenger" /></MemoryRouter>)
  await screen.findByText('Renovação desativada')
  expect(screen.queryByRole('button', { name: 'Cancelar renovação' })).toBeNull()
  expect(document.querySelector('time')?.dateTime).toBe(extension ? extended : expires)
})

it('keeps wallet and renewal responses scoped to the current account', async () => {
  let complete!: (response: Response) => void
  const oldPass = { ticket_id: 'old-pass', ticket_type_id: 'monthly-pass', issued_at: '2026-12-05T10:00:00Z',
    renewal: { enabled: true, status: 'active', attempt: 0, next_attempt_at: null, grace_ends_at: null } }
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([])
    if (init?.method === 'DELETE') return new Promise<Response>(resolve => { complete = resolve })
    return Response.json(new Headers(init?.headers).get('Authorization') === 'Bearer session-a' ? [oldPass] : [])
  }))
  const { rerender } = render(<MemoryRouter><WalletPage token="session-a" owner="passenger-a" /></MemoryRouter>)
  fireEvent.click(await screen.findByRole('button', { name: 'Cancelar renovação' }))
  rerender(<MemoryRouter><WalletPage token="session-b" owner="passenger-b" /></MemoryRouter>)
  complete(new Response(null, { status: 204 }))
  await screen.findByText('Ainda não tens bilhetes.')
  expect(screen.queryByText('Ref. old-pass')).toBeNull()
  expect(screen.queryByText(/Renovação cancelada/)).toBeNull()
})

it('loads and renders the signed QR code for a ticket in the wallet and retries on failure', async () => {
  let failOnce = true
  const request = vi.fn(async (url: string) => {
    if (url.includes('/tickets?')) {
      return Response.json([{ ticket_id: 'ticket-qr-1', issued_at: '2026-12-10T10:00:00Z', ticket_type_id: 'single-ride' }])
    }
    if (url.endsWith('/tickets/ticket-qr-1/qr')) {
      if (failOnce) {
        failOnce = false
        return new Response(null, { status: 503 })
      }
      return Response.json({ ticket_id: 'ticket-qr-1', token: 'v1.ticket-qr-1.signed-demo-token', issued_at: '2026-12-10T10:00:00Z' })
    }
    return new Response(null, { status: 404 })
  })
  vi.stubGlobal('fetch', request)
  render(<MemoryRouter><WalletPage token="session" owner="passenger" /></MemoryRouter>)
  fireEvent.click(await screen.findByRole('button', { name: 'Mostrar código QR' }))
  fireEvent.click(await screen.findByRole('button', { name: 'Tentar novamente' }))
  expect(await screen.findByRole('img', { name: 'Código QR do bilhete' })).toBeTruthy()
  expect(screen.getByText('v1.ticket-qr-1.signed-demo-token')).toBeTruthy()
  const qrCall = request.mock.calls.find(([url]) => url.endsWith('/tickets/ticket-qr-1/qr'))
  expect(qrCall).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Ocultar código QR' }))
  expect(screen.queryByRole('img', { name: 'Código QR do bilhete' })).toBeNull()
})

it('opens ticket history from the wallet and retries a later page without losing rows', async () => {
  const accepted = { id: 'a', occurred_at_local: '2026-10-25T01:28:00+00:00', bus_id: 'bus-a', outcome: 'accepted' }
  const rejected = { id: 'b', occurred_at_local: '2026-10-25T01:28:00+01:00', bus_id: 'bus-b', outcome: 'rejected', reason: 'expired' }
  let laterCalls = 0
  vi.stubGlobal('fetch', vi.fn(async (path: string) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname.endsWith('/tickets')) {
      return Response.json([{ ticket_id: 'ticket-1', issued_at: '2026-10-01T10:00:00Z', ticket_type_id: 'single-ride' }])
    }
    if (url.pathname.endsWith('/qr')) {
      return Response.json({ ticket_id: 'ticket-1', token: 'v1.ticket-1.demo', issued_at: '2026-10-01T10:00:00Z' })
    }
    expect(url.pathname).toBe('/api/v1/tickets/ticket-1/validations')
    const cursor = url.searchParams.get('cursor')
    if (!cursor) return Response.json({ items: [accepted], next_cursor: 'cursor+1' })
    expect(cursor).toBe('cursor+1')
    if (++laterCalls === 1) return new Response(null, { status: 503 })
    return Response.json({ items: [accepted, rejected], next_cursor: null })
  }))
  const wallet = (ticketId?: string) => <WalletPage token="session" owner="passenger" ticketId={ticketId} />
  render(<MemoryRouter initialEntries={['/wallet']}><Routes>
    <Route path="/wallet" element={wallet()} />
    <Route path="/wallet/ticket-1" element={wallet('ticket-1')} />
  </Routes></MemoryRouter>)
  fireEvent.click(await screen.findByRole('link', { name: 'Ver detalhes e validações' }))
  const history = within(await screen.findByRole('region', { name: 'Histórico de validações' }))
  fireEvent.click(history.getByRole('button', { name: 'Consultar validações' }))
  fireEvent.click(await history.findByRole('button', { name: 'Carregar mais validações' }))
  const retry = await history.findByRole('button', { name: 'Tentar novamente' })
  expect(history.getByText(/UTC\+00:00/)).toBeTruthy()
  fireEvent.click(retry)
  await history.findByText(/UTC\+01:00/)
  expect(history.getAllByRole('listitem').map(row => row.textContent)).toEqual([
    expect.stringContaining('bus-a · Aceite'),
    expect.stringContaining('bus-b · Recusada · Bilhete expirado'),
  ])
  fireEvent.click(screen.getByRole('button', { name: 'Mostrar código QR' }))
  expect(await screen.findByRole('img', { name: 'Código QR do bilhete' })).toBeTruthy()
})

it.each(['ticket', 'account'])('discards late history after a change of %s', async change => {
  const tickets = ['first', 'second'].map(ticket_id => ({
    ticket_id, issued_at: '2026-10-01T10:00:00Z', ticket_type_id: 'single-ride',
  }))
  let finish!: (response: Response) => void
  let oldSignal: AbortSignal | undefined
  vi.stubGlobal('fetch', vi.fn(async (path: string, init?: RequestInit) => {
    if (path.includes('/tickets?')) return Response.json(tickets)
    if (path.endsWith('/qr')) return Response.json({ ticket_id: 'first', token: 'demo', issued_at: tickets[0].issued_at })
    if (!finish && path.includes('/validations')) {
      oldSignal = init?.signal ?? undefined
      return new Promise<Response>(resolve => { finish = resolve })
    }
    return Response.json({ items: [], next_cursor: null })
  }))
  const wallet = (owner: string, ticketId: string) => <MemoryRouter>
    <WalletPage token={'session-' + owner} owner={owner} ticketId={ticketId} />
  </MemoryRouter>
  const view = render(wallet('a', 'first'))
  fireEvent.click(await screen.findByRole('button', { name: 'Consultar validações' }))
  view.rerender(change === 'ticket' ? wallet('a', 'second') : wallet('b', 'first'))
  expect(oldSignal?.aborted).toBe(true)
  await act(async () => finish(Response.json({ items: [
    { id: 'old', occurred_at_local: '2026-10-01T10:00:00Z', bus_id: 'old-private-bus', outcome: 'accepted' },
  ], next_cursor: null })))
  fireEvent.click(await screen.findByRole('button', { name: 'Consultar validações' }))
  expect(await screen.findByText(/ainda não tem validações/)).toBeTruthy()
  expect(screen.queryByText(/old-private-bus/)).toBeNull()
})

it('submits the lost-response test card when selected in checkout', async () => {
  let sentBody = ''
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', kind: 'single_ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/orders/')) return new Response(null, { status: 404 })
    if (init?.method === 'POST') {
      sentBody = String(init.body ?? '')
      return Response.json({ state: 'issued', ticket_id: 'ticket-lost-1' })
    }
    return new Response(null, { status: 404 })
  }))
  render(<MemoryRouter><TicketPage token="session" owner="passenger" /></MemoryRouter>)
  fireEvent.change(await screen.findByLabelText('Pagamento de demonstração'), { target: { value: 'lost' } })
  fireEvent.click(screen.getByRole('button', { name: /Comprar/ }))
  await screen.findByText('Bilhete emitido.')
  expect(JSON.parse(sentBody).card_number).toBe('4000000000009995')
})
