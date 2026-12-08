import { afterEach, expect, it, vi } from 'vitest'
import { loadTicketQr } from './ticketQr'

afterEach(() => vi.unstubAllGlobals())

it('requests the selected ticket without caching and preserves the exact token', async () => {
  const fetcher = vi.fn().mockResolvedValue(Response.json({
    ticket_id: 'ticket/1', token: 'opaque.v1.Token', issued_at: '2026-12-07T10:00:00Z',
  }))
  vi.stubGlobal('fetch', fetcher)
  const signal = new AbortController().signal
  await expect(loadTicketQr('ticket/1', 'session', signal)).resolves.toBe('opaque.v1.Token')
  expect(fetcher).toHaveBeenCalledWith('/api/v1/tickets/ticket%2F1/qr', {
    headers: { Authorization: 'Bearer session' }, cache: 'no-store', signal,
  })
})

it.each([[401, 'session'], [403, 'unavailable'], [404, 'unavailable'], [503, 'retry']] as const)(
  'maps HTTP %s to %s', async (status, kind) => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(null, { status })))
    await expect(loadTicketQr('a', 'session', new AbortController().signal)).rejects.toMatchObject({ kind })
  },
)

it.each([{ ticket_id: 'b', token: 'abc' }, { ticket_id: 'a', token: ' ' }, { ticket_id: 'a', token: 'é'.repeat(129) }])(
  'rejects unusable data', async (data) => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(Response.json({ ...data, issued_at: '2026-12-07T10:00:00Z' })))
    await expect(loadTicketQr('a', 'session', new AbortController().signal)).rejects.toMatchObject({ kind: 'retry' })
  },
)
