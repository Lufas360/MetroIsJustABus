import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { useAuth } from '../auth/context'
import { InboxContext } from './inboxContext'
import { discardForeignInbox, inboxCacheKey, inboxFetch, InboxInvalidCursor, InboxUnauthorized, persistInbox, readInboxStream, recoverInbox, type InboxBatch, type Notice } from './inbox'

const RECOVERY_INTERVAL = 30000
const REQUEST_TIMEOUT = 10000
const RECONNECT_DELAY = 5000

export default function InboxProvider({ children }: { children: ReactNode }) {
  const { state, logout } = useAuth()
  const session = state.status === 'authenticated' && state.user.role === 'passenger'
    ? { token: state.token, owner: state.user.id } : null
  return <PassengerNotifications key={session?.owner + ':' + session?.token} token={session?.token ?? ''} owner={session?.owner ?? ''} expire={logout}>
    {children}
  </PassengerNotifications>
}

function PassengerNotifications({ token, owner, expire, children }: {
  token: string; owner: string; expire: () => void; children: ReactNode
}) {
  const [initialCache] = useState(() => token ? recoverInbox(owner) : { owner, cursor: null, items: [] })
  const cache = useRef(initialCache)
  const [items, setItems] = useState(initialCache.items)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [attempt, setAttempt] = useState(0)
  const [expired, setExpired] = useState(false)
  const lifetime = useRef<AbortController | null>(null)
  const readLifetime = useRef<AbortController | null>(null)
  const pendingRead = useRef(false)
  const [markingRead, setMarkingRead] = useState(false)
  const [readError, setReadError] = useState('')

  useEffect(() => {
    const controller = new AbortController()
    readLifetime.current = controller
    return () => controller.abort()
  }, [])

  const endSession = useCallback(() => {
    const controller = lifetime.current
    if (!controller || controller.signal.aborted) return
    controller.abort()
    readLifetime.current?.abort()
    cache.current = { owner, cursor: null, items: [] }
    try { sessionStorage.removeItem(inboxCacheKey) } catch { /* Storage can be unavailable. */ }
    setExpired(true)
    expire()
  }, [expire, owner])

  useEffect(() => {
    if (!token) return
    discardForeignInbox(owner)
    const controller = new AbortController()
    lifetime.current = controller
    const { signal } = controller
    let running = false
    let requested = false
    let fallback = false
    let reconnect: ReturnType<typeof setTimeout>
    let poll: ReturnType<typeof setInterval>
    let readiness: ReturnType<typeof setTimeout>

    function merge(incoming: Notice[], cursor = cache.current.cursor) {
      const unique = new Map(cache.current.items.map(item => [item.id, item]))
      for (const item of incoming) {
        const previous = unique.get(item.id)
        unique.set(item.id, { ...item, read_at: item.read_at ?? previous?.read_at ?? null })
      }
      cache.current = { owner, cursor, items: [...unique.values()] }
      persistInbox(cache.current)
      setItems(cache.current.items)
    }

    async function readPage() {
      const query = cache.current.cursor ? '?' + new URLSearchParams({ since: cache.current.cursor }) : ''
      const request = new AbortController()
      const timer = setTimeout(() => request.abort(), REQUEST_TIMEOUT)
      try {
        const response = await inboxFetch('notifications' + query, token, AbortSignal.any([signal, request.signal]))
        const page = await response.json() as InboxBatch
        request.signal.throwIfAborted()
        return page
      } finally { clearTimeout(timer) }
    }

    async function catchUp(queue = true) {
      if (signal.aborted) return
      if (running) { requested ||= queue; return }
      running = true
      try {
        do {
          requested = false
          try {
            let reset = false
            while (!signal.aborted) {
              let page: InboxBatch
              try { page = await readPage() }
              catch (reason) {
                if (!(reason instanceof InboxInvalidCursor) || reset || !cache.current.cursor || signal.aborted) throw reason
                reset = true
                merge([], null)
                continue
              }
              if (signal.aborted || page.items.length === 0) break
              if (!page.next_since || page.next_since === cache.current.cursor) throw new Error('Invalid inbox cursor')
              merge(page.items, page.next_since)
            }
            if (!signal.aborted) { setLoading(false); setError('') }
          } catch (reason) {
            if (signal.aborted) return
            if (reason instanceof InboxUnauthorized) endSession()
            else setError('Não foi possível atualizar as notificações.')
          }
        } while (requested && !signal.aborted)
      } finally { running = false }
    }

    function startFallback() {
      if (fallback || signal.aborted) return
      fallback = true
      requested = false
      clearInterval(poll)
      void catchUp(false)
      poll = setInterval(() => { void catchUp(false) }, RECOVERY_INTERVAL)
    }

    async function connect() {
      const stream = new AbortController()
      const streamSignal = AbortSignal.any([signal, stream.signal])
      let ready = false
      readiness = setTimeout(() => { startFallback(); stream.abort() }, RECOVERY_INTERVAL)
      try {
        await readInboxStream(token, streamSignal, event => {
          if (streamSignal.aborted) return
          if (event.kind === 'ready') {
            if (ready) return
            ready = true
            clearTimeout(readiness)
            fallback = false
            clearInterval(poll)
            poll = setInterval(() => { void catchUp() }, RECOVERY_INTERVAL)
          } else {
            if (!ready) return
            merge([event.notice])
          }
          void catchUp()
        })
      } catch (reason) {
        if (reason instanceof InboxUnauthorized && !streamSignal.aborted) endSession()
      } finally { clearTimeout(readiness) }
      if (!signal.aborted) {
        startFallback()
        reconnect = setTimeout(connect, RECONNECT_DELAY)
      }
    }

    function clearTimers() {
      clearInterval(poll)
      clearTimeout(reconnect)
      clearTimeout(readiness)
    }
    signal.addEventListener('abort', clearTimers, { once: true })
    void connect()
    return () => controller.abort()
  }, [token, owner, endSession, attempt])

  async function markRead(id: string) {
    const session = readLifetime.current?.signal
    if (!session || session.aborted || pendingRead.current) return
    pendingRead.current = true
    setMarkingRead(true)
    setReadError('')
    const signal = AbortSignal.any([session, AbortSignal.timeout(REQUEST_TIMEOUT)])
    try {
      const response = await inboxFetch('notifications/' + encodeURIComponent(id) + '/read', token, signal, { method: 'POST' })
      const notice = await response.json() as Notice
      signal.throwIfAborted()
      cache.current = { ...cache.current, items: cache.current.items.map(item => item.id === id ? notice : item) }
      persistInbox(cache.current)
      setItems(cache.current.items)
    } catch (reason) {
      if (session.aborted) return
      if (reason instanceof InboxUnauthorized) endSession()
      else setReadError('Não foi possível guardar a alteração. Tenta novamente.')
    } finally {
      pendingRead.current = false
      if (!session.aborted) setMarkingRead(false)
    }
  }

  return <InboxContext.Provider value={token ? {
    items, loading, error, expired, endSession, markRead, markingRead, readError,
    retry: () => { setError(''); setAttempt(value => value + 1) },
  } : null}>{children}</InboxContext.Provider>
}
