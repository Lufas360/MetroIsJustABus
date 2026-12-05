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

export function persistInbox(cache: InboxCache) {
  try { sessionStorage.setItem(inboxCacheKey, JSON.stringify(cache)) } catch { /* Continue with the in-memory checkpoint. */ }
}

export class InboxUnauthorized extends Error {}

export async function inboxFetch(path: string, token: string, signal: AbortSignal, options: RequestInit = {}) {
  const headers = new Headers(options.headers)
  headers.set('Authorization', 'Bearer ' + token)
  const response = await fetch('/api/v1/' + path, { ...options, headers, signal, cache: 'no-store' })
  if (response.status === 401) throw new InboxUnauthorized()
  if (!response.ok) throw new Error('Inbox request failed')
  return response
}

export async function readInboxStream(
  token: string, signal: AbortSignal, onUpdate: () => void,
) {
  const response = await inboxFetch('notifications/stream', token, signal, {
    headers: { Accept: 'text/event-stream' },
  })
  if (!response.body || !response.headers.get('Content-Type')?.startsWith('text/event-stream')) {
    throw new Error('Missing inbox stream')
  }
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader()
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
        if (lines.includes(': ready') || lines.includes('event: notification')) onUpdate()
        boundary = /\r?\n\r?\n/.exec(pending)
      }
      if (pending.length > 65536) throw new Error('Oversized inbox event')
    }
  } finally {
    await reader.cancel().catch(() => undefined)
  }
}
