import { afterEach, expect, it, vi } from 'vitest'
import { InboxUnauthorized, readInboxStream } from './inbox'

afterEach(() => vi.unstubAllGlobals())

it('handles split SSE frames with bearer auth and terminates on session expiry', async () => {
  const encoder = new TextEncoder()
  const response = new Response(new ReadableStream({
    start(stream) {
      stream.enqueue(encoder.encode(': ready\r\n\r'))
      stream.enqueue(encoder.encode('\nevent: notification\ndata: {}\n\nevent: auth_expired\ndata: {}\n\n'))
      stream.close()
    },
  }), { headers: { 'Content-Type': 'text/event-stream' } })
  const fetcher = vi.fn<(url: string, init: RequestInit) => Promise<Response>>().mockResolvedValue(response)
  vi.stubGlobal('fetch', fetcher)
  const update = vi.fn()
  await expect(readInboxStream('session', new AbortController().signal, update)).rejects.toBeInstanceOf(InboxUnauthorized)
  expect(update).toHaveBeenCalledTimes(2)
  expect(fetcher.mock.calls[0][0]).toBe('/api/v1/notifications/stream')
  expect(new Headers(fetcher.mock.calls[0][1].headers).get('Authorization')).toBe('Bearer session')
})
