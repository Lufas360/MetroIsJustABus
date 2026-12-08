// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import TicketQrView from './TicketQrView'
import jsQR from 'jsqr'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

const props = { ticketId: 'a', label: 'Viagem simples · a', session: 'session', onClose: vi.fn(), onExpired: vi.fn() }
const credential = (id: string) => Response.json({
  ticket_id: id, token: 'opaque.' + id, issued_at: '2026-12-07T10:00:00Z',
})

it('recovers from a temporary failure with only a second credential read', async () => {
  const fetcher = vi.fn().mockResolvedValueOnce(new Response(null, { status: 503 })).mockResolvedValueOnce(credential('a'))
  vi.stubGlobal('fetch', fetcher)
  render(<TicketQrView {...props} />)
  fireEvent.click(await screen.findByRole('button', { name: 'Tentar novamente' }))
  expect(await screen.findByRole('img', { name: 'QR do bilhete' })).toBeTruthy()
  expect(fetcher.mock.calls.map(([url]) => url)).toEqual(['/api/v1/tickets/a/qr', '/api/v1/tickets/a/qr'])
})

it('ignores a late response from a previous selection', async () => {
  let finish!: (response: Response) => void
  const fetcher = vi.fn().mockReturnValueOnce(new Promise<Response>(resolve => { finish = resolve }))
    .mockResolvedValueOnce(credential('b'))
  vi.stubGlobal('fetch', fetcher)
  const { rerender } = render(<TicketQrView key="a" {...props} />)
  rerender(<TicketQrView key="b" {...props} ticketId="b" label="Viagem simples · b" />)
  const current = await screen.findByRole('img', { name: 'QR do bilhete' })
  const markup = current.outerHTML
  await act(async () => finish(credential('a')))
  expect(screen.getByRole('img', { name: 'QR do bilhete' }).outerHTML).toBe(markup)
})

it('invalidates the session after the producer reports its expiry', async () => {
  const onExpired = vi.fn()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(null, { status: 401 })))
  render(<TicketQrView {...props} onExpired={onExpired} />)
  expect(screen.queryByRole('img')).toBeNull()
  expect((await screen.findByRole('alert')).textContent).toMatch(/sessão expirou/)
  expect(onExpired).toHaveBeenCalledOnce()
})

it('times out even when the transport does not settle on abort', async () => {
  vi.useFakeTimers()
  vi.stubGlobal('fetch', vi.fn().mockReturnValue(new Promise(() => {})))
  render(<TicketQrView {...props} />)
  await act(async () => vi.advanceTimersByTimeAsync(10000))
  expect(screen.getByRole('button', { name: 'Tentar novamente' })).toBeTruthy()
})

it('renders a QR that decodes to the producer credential', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(credential('a')))
  render(<TicketQrView {...props} />)
  const svg = await screen.findByRole('img', { name: 'QR do bilhete' })
  const [, , modules] = svg.getAttribute('viewBox')!.split(' ').map(Number)
  const scale = 5
  const side = modules * scale
  const pixels = new Uint8ClampedArray(side * side * 4).fill(255)
  const path = svg.querySelectorAll('path')[1].getAttribute('d')!
  for (const [, start, row, count] of path.matchAll(/M(\d+)[ ,](\d+)\s*h(\d+)v1H\d+z/g)) {
    for (let y = Number(row) * scale; y < (Number(row) + 1) * scale; y++) {
      for (let x = Number(start) * scale; x < (Number(start) + Number(count)) * scale; x++) {
        const offset = (y * side + x) * 4
        pixels.fill(0, offset, offset + 3)
      }
    }
  }
  expect(jsQR(pixels, side, side)?.data).toBe('opaque.a')
})
