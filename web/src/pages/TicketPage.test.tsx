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
      ticket_id: 'ticket-' + index, issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride',
    })))
  }))
  render(<TicketPage token="session" owner="passenger" onSessionExpired={() => {}} />)
  await screen.findByText('Ref. ticket-0')
  expect(screen.queryByText('Ref. ticket-3')).toBeNull()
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
  const open = () => render(<TicketPage token="session" owner="passenger" onSessionExpired={() => {}} />)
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

const firstQrPath = '/api/v1/tickets/ticket-0/qr'
const secondQrPath = '/api/v1/tickets/ticket-1/qr'
const signedFixture = 'v1.ticket-fixture.1796205600.fixture-signature'

function qrWallet(handle: (path: string, init?: RequestInit) => Response | Promise<Response>, onSessionExpired = vi.fn()) {
  const request = vi.fn(async (path: string, init?: RequestInit) => {
    if (path.endsWith('/ticket-types')) return Response.json([])
    if (path.startsWith('/api/v1/tickets?')) return Response.json([0, 1].map(index => ({
      ticket_id: 'ticket-' + index, issued_at: '2026-12-01T10:00:00Z', ticket_type_id: 'single-ride',
    })))
    return handle(path, init)
  })
  vi.stubGlobal('fetch', request)
  render(<TicketPage token="session" owner="passenger" onSessionExpired={onSessionExpired} />)
  return request
}

it('fetches the signed QR only when opened and keeps the token out of storage and visible text', async () => {
  const request = qrWallet(() => Response.json({ ticket_id: 'ticket-0', token: signedFixture }))
  const [toggle] = await screen.findAllByRole('button', { name: 'Mostrar QR' })
  expect(request.mock.calls.some(([path]) => path.endsWith('/qr'))).toBe(false)
  fireEvent.click(toggle)
  expect((await screen.findByRole('img', { name: 'Código QR do bilhete' })).querySelectorAll('path')).toHaveLength(2)
  expect(toggle.getAttribute('aria-expanded')).toBe('true')
  expect(request).toHaveBeenLastCalledWith(firstQrPath, expect.objectContaining({
    headers: { Authorization: 'Bearer session' }, cache: 'no-store', signal: expect.any(AbortSignal),
  }))
  expect(document.body.textContent).not.toContain(signedFixture)
  expect(sessionStorage.length).toBe(0)
  expect(localStorage.length).toBe(0)
  fireEvent.click(toggle)
  expect(screen.queryByRole('img')).toBeNull()
})

it('aborts the previous QR request when opening another ticket and ignores its late result', async () => {
  let completeFirst!: (response: Response) => void
  const first = new Promise<Response>(resolve => { completeFirst = resolve })
  const request = qrWallet(path => path === firstQrPath ? first : Response.json({ ticket_id: 'ticket-1', token: signedFixture }))
  const [firstToggle, secondToggle] = await screen.findAllByRole('button', { name: 'Mostrar QR' })
  fireEvent.click(firstToggle)
  await screen.findByText('A preparar o código QR…')
  fireEvent.click(secondToggle)
  await screen.findByRole('img', { name: 'Código QR do bilhete' })
  const firstCall = request.mock.calls.find(([path]) => path === firstQrPath)
  expect(firstCall?.[1]?.signal?.aborted).toBe(true)
  expect(request.mock.calls.some(([path]) => path === secondQrPath)).toBe(true)
  completeFirst(Response.json({ ticket_id: 'ticket-0', token: signedFixture }))
  expect(firstToggle.getAttribute('aria-expanded')).toBe('false')
  expect(screen.getAllByRole('img')).toHaveLength(1)
})

it('retries a transient failure for the same ticket', async () => {
  const qr = vi.fn()
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(Response.json({ ticket_id: 'ticket-0', token: signedFixture }))
  const request = qrWallet(qr)
  fireEvent.click((await screen.findAllByRole('button', { name: 'Mostrar QR' }))[0])
  fireEvent.click(await screen.findByRole('button', { name: 'Tentar novamente' }))
  await screen.findByRole('img', { name: 'Código QR do bilhete' })
  expect(request.mock.calls.filter(([path]) => path === firstQrPath)).toHaveLength(2)
})

it.each([403, 404])('shows an unavailable QR after HTTP %s', async status => {
  qrWallet(() => new Response(null, { status }))
  fireEvent.click((await screen.findAllByRole('button', { name: 'Mostrar QR' }))[0])
  expect((await screen.findByRole('alert')).textContent).toContain('indisponível')
  expect(screen.queryByRole('img')).toBeNull()
})

it('offers a new sign-in after the server rejects an expired session', async () => {
  const onSessionExpired = vi.fn()
  qrWallet(() => new Response(null, { status: 401 }), onSessionExpired)
  fireEvent.click((await screen.findAllByRole('button', { name: 'Mostrar QR' }))[0])
  fireEvent.click(await screen.findByRole('button', { name: 'Iniciar sessão novamente' }))
  expect(onSessionExpired).toHaveBeenCalledOnce()
  expect(screen.queryByRole('img')).toBeNull()
})

it('buys a monthly pass using the selected fare and cancels renewal without changing validity', async () => {
  const validUntil = '2027-01-05T10:00:00Z'
  let enabled = true
  const request = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/ticket-types')) return Response.json([
      { id: 'single-ride', currency: 'EUR', price_cents: 150 },
      { id: 'monthly-pass', currency: 'EUR', price_cents: 3000, kind: 'pass_monthly' },
    ])
    if (url.includes('/orders/')) return new Response(null, { status: 404 })
    if (url.endsWith('/orders')) return Response.json({ state: 'issued' })
    if (url.endsWith('/renewal') && init?.method === 'DELETE') {
      enabled = false
      return new Response(null, { status: 204 })
    }
    return Response.json([{ ticket_id: 'ticket-pass', issued_at: '2026-12-05T10:00:00Z',
      ticket_type_id: 'monthly-pass', valid_until: validUntil,
      renewal: { enabled, status: 'active', next_attempt_at: validUntil },
    }])
  })
  vi.stubGlobal('fetch', request)
  render(<TicketPage token="session" owner="passenger" onSessionExpired={() => {}} />)
  fireEvent.change(await screen.findByLabelText('Tipo de bilhete'), { target: { value: 'monthly-pass' } })
  fireEvent.click(screen.getByRole('button', { name: /Comprar/ }))
  await screen.findByText('Bilhete emitido.')
  const purchase = request.mock.calls.find(([url]) => url.endsWith('/orders'))?.[1]
  expect(JSON.parse(String(purchase?.body)).ticket_type_id).toBe('monthly-pass')
  expect(new Headers(purchase?.headers).get('Idempotency-Key')).toBeTruthy()
  fireEvent.click(await screen.findByRole('button', { name: /Cancelar renova/ }))
  await screen.findByText(/desativada/)
  expect(document.querySelector('time')?.dateTime).toBe(validUntil)
})
