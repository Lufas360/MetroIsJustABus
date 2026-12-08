import { afterEach, expect, it, vi } from 'vitest'
import { inboxFetch, InboxInvalidCursor, InboxUnauthorized, readInboxStream } from './inbox'

afterEach(() => vi.unstubAllGlobals())

it('handles split SSE frames with bearer auth and terminates on session expiry', async () => {
  const notice = { id: 'one', title: 'Aviso', body: 'Test', created_at: '2026-12-08T10:00:00Z', read_at: null }
  const encoder = new TextEncoder()
  const response = new Response(new ReadableStream({
    start(stream) {
      stream.enqueue(encoder.encode(': ready\r\n\r'))
      stream.enqueue(encoder.encode('\nevent: notification\ndata: '))
      stream.enqueue(encoder.encode(JSON.stringify(notice) + '\n\nevent: auth_expired\ndata: {}\n\n'
        + 'event: notification\ndata: ' + JSON.stringify({ ...notice, id: 'after-expiry' }) + '\n\n'))
      stream.close()
    },
  }), { headers: { 'Content-Type': 'text/event-stream' } })
  const fetcher = vi.fn<(url: string, init: RequestInit) => Promise<Response>>().mockResolvedValue(response)
  vi.stubGlobal('fetch', fetcher)
  const update = vi.fn()
  await expect(readInboxStream('session', new AbortController().signal, update)).rejects.toBeInstanceOf(InboxUnauthorized)
  expect(update.mock.calls).toEqual([[{ kind: 'ready' }], [{ kind: 'notification', notice }]])
  expect(fetcher.mock.calls[0][0]).toBe('/api/v1/notifications/stream')
  expect(new Headers(fetcher.mock.calls[0][1].headers).get('Authorization')).toBe('Bearer session')
})

it('emits ready and valid live payloads and ignores malformed data', async () => {
  const notice = { id: 'one', title: 'Aviso', body: 'Alteração', created_at: '2026-12-08T10:00:00Z', read_at: null }
  const wire = ': ready\n\nevent: notification\ndata: {\n\nevent: notification\ndata: '
    + JSON.stringify(notice) + '\n\nevent: notification\ndata: ' + JSON.stringify({ ...notice, id: 'two' }) + '\n\n'
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(wire, {
    headers: { 'Content-Type': 'text/event-stream' },
  })))
  const event = vi.fn()
  await readInboxStream('session', new AbortController().signal, event)
  expect(event.mock.calls).toEqual([
    [{ kind: 'ready' }], [{ kind: 'notification', notice }], [{ kind: 'notification', notice: { ...notice, id: 'two' } }],
  ])
})

it('identifies an unauthorized stream response', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(null, { status: 401 })))
  await expect(readInboxStream('session', new AbortController().signal, vi.fn())).rejects.toBeInstanceOf(InboxUnauthorized)
})

it('classifies invalid cursor responses without treating other 400s as a reset', async () => {
  vi.stubGlobal('fetch', vi.fn()
    .mockResolvedValueOnce(Response.json({ error: 'invalid_cursor' }, { status: 400 }))
    .mockResolvedValueOnce(Response.json({ error: 'invalid_cursor' }, { status: 400 }))
    .mockResolvedValueOnce(Response.json({ error: 'invalid_request' }, { status: 400 })))
  const read = () => inboxFetch('notifications?since=invalid', 'session', new AbortController().signal)
  await expect(read()).rejects.toBeInstanceOf(InboxInvalidCursor)
  await expect(inboxFetch('notifications', 'session', new AbortController().signal)).rejects.toBeInstanceOf(InboxInvalidCursor)
  await expect(read()).rejects.not.toBeInstanceOf(InboxInvalidCursor)
})
