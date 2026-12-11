
import { afterEach, expect, it, vi } from 'vitest'
import { loadTicketValidations } from './ticketValidations'

afterEach(() => vi.unstubAllGlobals())

it('requests the selected history with a private session and opaque cursor', async () => {
  const fetcher = vi.fn(async () => Response.json({ items: [], next_cursor: 'next' }))
  vi.stubGlobal('fetch', fetcher)
  const signal = new AbortController().signal
  await expect(loadTicketValidations('ticket/id', 'session', signal, 'cursor+/=')).resolves.toEqual({ items: [], next_cursor: 'next' })
  expect(fetcher).toHaveBeenCalledWith('/api/v1/tickets/ticket%2Fid/validations?cursor=cursor%2B%2F%3D',
    { headers: { Authorization: 'Bearer session' }, cache: 'no-store', signal })
})

it.each([401, 404, 503])('preserves the producer status %i for presentation and retry', async status => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status })))
  await expect(loadTicketValidations('ticket', 'session', new AbortController().signal)).rejects.toMatchObject({ status })
})
