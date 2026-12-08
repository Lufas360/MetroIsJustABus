export type TargetKind = 'line' | 'stop' | 'trip'
export type Subscription = { id: string; target_kind: TargetKind; target_id: string }
export type Notice = { id: string; title: string; body: string; created_at: string; read_at: string | null }
export type InboxBatch = { items: Notice[]; next_since: string | null }

export const inboxCacheKey = 'metro.passenger.inbox.v1'
type InboxCache = { owner: string; cursor: string | null; items: Notice[] }

export function recoverInbox(owner: string): InboxCache {
  try {
    const saved = JSON.parse(sessionStorage.getItem(inboxCacheKey) ?? 'null') as InboxCache | null
    if (saved?.owner === owner && (saved.cursor === null || typeof saved.cursor === 'string') && Array.isArray(saved.items)) return saved
  } catch { /* Replay from the server if browser storage is unavailable. */ }
  return { owner, cursor: null, items: [] }
}

export function discardForeignInbox(owner: string) {
  try {
    const saved = JSON.parse(sessionStorage.getItem(inboxCacheKey) ?? 'null') as InboxCache | null
    if (saved && saved.owner !== owner) sessionStorage.removeItem(inboxCacheKey)
  } catch { /* Storage can be unavailable. */ }
}

export function persistInbox(cache: InboxCache) {
  try { sessionStorage.setItem(inboxCacheKey, JSON.stringify(cache)) } catch { /* Continue with the in-memory checkpoint. */ }
}

export class InboxUnauthorized extends Error {}
export class InboxInvalidCursor extends Error {}

type InboxStreamEvent = { kind: 'ready' } | { kind: 'notification'; notice: Notice }

function isNotice(value: unknown): value is Notice {
  if (typeof value !== 'object' || value === null) return false
  const notice = value as Partial<Notice>
  return typeof notice.id === 'string' && typeof notice.title === 'string' && typeof notice.body === 'string'
    && typeof notice.created_at === 'string' && Number.isFinite(Date.parse(notice.created_at))
    && (notice.read_at === null || typeof notice.read_at === 'string')
}

export async function inboxFetch(path: string, token: string, signal: AbortSignal, options: RequestInit = {}) {
  const headers = new Headers(options.headers)
  headers.set('Authorization', 'Bearer ' + token)
  const response = await fetch('/api/v1/' + path, { ...options, headers, signal, cache: 'no-store' })
  if (response.status === 401) throw new InboxUnauthorized()
  if (response.status === 400 && (path === 'notifications' || path.startsWith('notifications?'))) {
    const body = await response.json().catch(() => null) as { error?: string } | null
    if (body?.error === 'invalid_cursor') throw new InboxInvalidCursor()
  }
  if (!response.ok) throw new Error('Inbox request failed')
  return response
}

export async function readInboxStream(
  token: string, signal: AbortSignal, onEvent: (event: InboxStreamEvent) => void,
) {
  const response = await inboxFetch('notifications/stream', token, signal, {
    headers: { Accept: 'text/event-stream' },
  })
  if (!response.body || !response.headers.get('Content-Type')?.startsWith('text/event-stream')) {
    throw new Error('Missing inbox stream')
  }
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader()
  const cancel = () => { void reader.cancel().catch(() => undefined) }
  signal.addEventListener('abort', cancel, { once: true })
  if (signal.aborted) cancel()
  let pending = ''
  try {
    for (;;) {
      const { value, done } = await reader.read()
      if (done) return
      pending += value
      let boundary = /\r?\n\r?\n/.exec(pending)
      while (boundary) {
        const lines = pending.slice(0, boundary.index).split(/\r?\n/)
        pending = pending.slice(boundary.index + boundary[0].length)
        if (lines.includes('event: auth_expired')) throw new InboxUnauthorized()
        if (lines.includes(': ready')) onEvent({ kind: 'ready' })
        if (lines.includes('event: notification')) {
          const payload = lines.filter(line => line.startsWith('data:')).map(line => line.slice(5).trimStart()).join('\n')
          let value: unknown
          try { value = JSON.parse(payload) } catch { value = null }
          if (isNotice(value)) onEvent({ kind: 'notification', notice: value })
        }
        boundary = /\r?\n\r?\n/.exec(pending)
      }
      if (pending.length > 65536) throw new Error('Oversized inbox event')
    }
  } finally {
    signal.removeEventListener('abort', cancel)
    await reader.cancel().catch(() => undefined)
  }
}
