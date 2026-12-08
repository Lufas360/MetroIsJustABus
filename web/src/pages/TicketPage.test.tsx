// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import AuthProvider from '../auth/AuthProvider'
import LoginPage from './LoginPage'
import TicketPage, { PassengerTickets } from './TicketPage'

afterEach(() => { cleanup(); sessionStorage.clear(); vi.unstubAllGlobals() })

it('pages through the wallet while the purchase control stays available', async () => {
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    return Response.json(Array.from({ length: 4 }, (_, index) => ({
      ticket_id: 'ticket-' + index, issued_at: '2026-12-01T10:00:00Z', ticket_type_id: index === 2 ? 'pass-3-day' : 'single-ride',
    })))
  }))
  render(<TicketPage token="session" owner="passenger" />)
  await screen.findByText('Ref. ticket-0')
  expect(screen.queryByText('Ref. ticket-3')).toBeNull()
  expect(screen.queryByRole('button', { name: 'Mostrar código QR do bilhete ticket-2' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Seguinte' }))
  expect(screen.getByText('Ref. ticket-3')).toBeTruthy()
  expect(screen.queryByText('Ref. ticket-0')).toBeNull()
  expect(screen.getByRole('button', { name: /Comprar/ })).toBeTruthy()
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
    return Response.json({ state: 'issued' })
  }))
  const open = () => render(<TicketPage token="session" owner="passenger" />)
  const first = open()
  fireEvent.click(await screen.findByRole('button', { name: /Comprar/ }))
  await screen.findByText(/Não foi possível confirmar/)
  first.unmount()
  open()
  await screen.findByText('Ref. ticket-1')
  expect(keys).toHaveLength(2)
  expect(keys[1]).toBe(keys[0])
  expect(sessionStorage.getItem('metro.purchase.passenger')).toBeNull()
})

function openTickets() {
  render(<MemoryRouter initialEntries={['/tickets']}><AuthProvider><Routes>
    <Route path="/tickets" element={<PassengerTickets />} />
    <Route path="/login" element={<LoginPage />} />
  </Routes></AuthProvider></MemoryRouter>)
}

it('returns a verified passenger to the wallet after sign-in', async () => {
  const request = vi.fn<(url: string, init?: RequestInit) => Promise<Response>>(async (url) => {
    if (url.endsWith('/login')) return Response.json({ access_token: 'fixture-token', expires_in: 3600, token_type: 'Bearer' })
    if (url.endsWith('/me')) return Response.json({ id: 'fixture-owner', email: 'passenger@example.test', role: 'passenger' })
    if (url.endsWith('/ticket-types')) return Response.json([{ id: 'single-ride', currency: 'EUR', price_cents: 150 }])
    if (url.includes('/tickets?')) return Response.json([])
    return new Response(null, { status: 404 })
  })
  vi.stubGlobal('fetch', request)
  openTickets()
  await screen.findByRole('heading', { name: 'Aceder aos bilhetes' })
  expect(request).not.toHaveBeenCalled()
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'passenger@example.test' } })
  fireEvent.change(screen.getByLabelText('Palavra-passe'), { target: { value: 'fixture-password' } })
  fireEvent.click(screen.getByRole('button', { name: 'Entrar' }))
  await screen.findByText('Ainda não tens bilhetes.')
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
    render(<TicketPage token="session" owner="passenger" />)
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
    return Response.json({ state })
  })
  vi.stubGlobal('fetch', request)
  const first = render(<TicketPage token="session" owner="passenger" />)
  fireEvent.click(await screen.findByRole('button', { name: /Comprar/ }))
  await screen.findByText(/Não foi possível confirmar/)
  first.unmount()
  render(<TicketPage token="session" owner="passenger" />)
  await screen.findByText(/A aguardar confirmação/)
  fireEvent.click(screen.getByRole('button', { name: 'Consultar estado' }))
  await screen.findByText(/Pagamento aceite/)
  fireEvent.click(screen.getByRole('button', { name: 'Consultar estado' }))
  await screen.findByText('Ref. ticket-1')
  expect(screen.getAllByText('Ref. ticket-1')).toHaveLength(1)
  expect(request.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1)
  expect(lookups).toBe(3)
  expect(sessionStorage.getItem('metro.purchase.passenger')).toBeNull()
})

it('opens an owned wallet ticket and clears the code when the session changes', async () => {
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/qr')) {
      return Response.json({ ticket_id: 'ticket-1', token: 'opaque.1', issued_at: '2026-12-01T10:00:00Z' })
    }
    if (url.endsWith('/ticket-types')) return Response.json([])
    return Response.json([{ ticket_id: 'ticket-1', issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride' }])
  }))
  const { rerender } = render(<TicketPage token="session" owner="passenger" />)
  fireEvent.click(await screen.findByRole('button', { name: 'Mostrar código QR do bilhete ticket-1' }))
  expect(await screen.findByRole('img', { name: 'QR do bilhete' })).toBeTruthy()
  rerender(<TicketPage token="new-session" owner="passenger" />)
  expect(screen.queryByRole('img', { name: 'QR do bilhete' })).toBeNull()
})

it('returns to login and removes private wallet details when QR access expires', async () => {
  sessionStorage.setItem('metro.passenger.session.v1', JSON.stringify({
    token: 'session', expiresAt: Date.now() + 60000,
  }))
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/me')) return Response.json({ id: 'owner', email: 'owner@example.test', role: 'passenger' })
    if (url.endsWith('/ticket-types')) return Response.json([])
    if (url.endsWith('/qr')) return new Response(null, { status: 401 })
    return Response.json([{ ticket_id: 'ticket-1', issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride' }])
  }))
  render(<MemoryRouter initialEntries={['/tickets']}><AuthProvider><Routes>
    <Route path="/tickets" element={<PassengerTickets />} />
    <Route path="/login" element={<LoginPage />} />
  </Routes></AuthProvider></MemoryRouter>)
  fireEvent.click(await screen.findByRole('button', { name: 'Mostrar código QR do bilhete ticket-1' }))
  await screen.findByRole('heading', { name: 'Aceder aos bilhetes' })
  expect(screen.queryByText('Ref. ticket-1')).toBeNull()
  expect(screen.queryByRole('img', { name: 'QR do bilhete' })).toBeNull()
  expect(sessionStorage.getItem('metro.passenger.session.v1')).toBeNull()
})
