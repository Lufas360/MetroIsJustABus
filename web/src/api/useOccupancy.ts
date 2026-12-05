import { useEffect, useState } from 'react'
import { api } from './client'
import type { LiveTripOccupancy } from './types'

export function useOccupancy(enabled: boolean) {
  const [trips, setTrips] = useState<LiveTripOccupancy[]>([])

  useEffect(() => {
    if (!enabled) return
    const lifetime = new AbortController()
    let retry: ReturnType<typeof setTimeout>

    async function refresh() {
      const timeout = AbortSignal.timeout(8000)
      const signal = AbortSignal.any([lifetime.signal, timeout])
      try {
        const response = await api.liveTripOccupancy(signal)
        if (!lifetime.signal.aborted) setTrips(Array.isArray(response) && !signal.aborted ? response : [])
      } catch {
        if (!lifetime.signal.aborted) setTrips([])
      } finally {
        if (!lifetime.signal.aborted) retry = setTimeout(refresh, 5000)
      }
    }

    void refresh()
    return () => { lifetime.abort(); clearTimeout(retry) }
  }, [enabled])

  return trips
}
