
import { useEffect, useState } from 'react'
import { ApiRequestError } from './client'

export interface Disruption {
  id: string
  kind: 'delay' | 'cancellation' | 'diversion' | 'other'
  description: string
  dated_trip_id: string | null
  scopes: { kind: 'trip' | 'line' | 'stop'; id: string }[]
  starts_at: string
  ends_at: string | null
}

type Page = { items: Disruption[]; next_cursor: string | null; automatic_may_be_out_of_date: boolean }
type Feed = { items: Disruption[]; stale: boolean }

export async function loadDisruptions(signal: AbortSignal): Promise<Feed> {
  const items = new Map<string, Disruption>()
  const seen = new Set<string>()
  let cursor: string | null = null
  let stale = false
  do {
    const params = new URLSearchParams({ limit: '100' })
    if (cursor) params.set('cursor', cursor)
    const response = await fetch('/api/v1/disruptions?' + params, { cache: 'no-store', signal })
    if (!response.ok) throw new ApiRequestError(response.status)
    const page: Page = await response.json()
    signal.throwIfAborted()
    for (const item of page.items) items.set(item.id, item)
    stale ||= page.automatic_may_be_out_of_date
    cursor = page.next_cursor
    if (cursor && seen.has(cursor)) throw new Error('Repeated disruption cursor')
    if (cursor) seen.add(cursor)
  } while (cursor)
  return { items: [...items.values()], stale }
}

export function useDisruptions(enabled = true) {
  const [feed, setFeed] = useState<Feed & { failed: boolean }>({ items: [], stale: false, failed: false })
  useEffect(() => {
    if (!enabled) return
    const lifetime = new AbortController()
    let timer: ReturnType<typeof setTimeout>
    async function refresh() {
      try {
        const response = await loadDisruptions(AbortSignal.any([lifetime.signal, AbortSignal.timeout(10_000)]))
        if (!lifetime.signal.aborted) setFeed({ ...response, failed: false })
      } catch {
        if (!lifetime.signal.aborted) setFeed(previous => ({ ...previous, stale: true, failed: true }))
      }
      if (!lifetime.signal.aborted) timer = setTimeout(refresh, 30_000)
    }
    void refresh()
    return () => { lifetime.abort(); clearTimeout(timer) }
  }, [enabled])
  return feed
}
