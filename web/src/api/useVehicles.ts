import { useEffect, useState } from 'react'
import { api } from './client'
import type { VehicleSnapshot } from './types'

function isVehicle(value: unknown): value is VehicleSnapshot {
  if (!value || typeof value !== 'object') return false
  const v = value as VehicleSnapshot
  return typeof v.vehicle_id === 'string' && (v.trip_id === null || typeof v.trip_id === 'string')
    && Number.isFinite(v.lat) && Math.abs(v.lat) <= 90 && Number.isFinite(v.lon) && Math.abs(v.lon) <= 180
    && typeof v.recorded_at === 'string' && Number.isFinite(Date.parse(v.recorded_at)) && typeof v.stale === 'boolean'
    && (v.delay_seconds == null || Number.isInteger(v.delay_seconds))
    && (v.trip_known === undefined || typeof v.trip_known === 'boolean')
    && (v.status == null || ['in_service', 'breakdown', 'out_of_service'].includes(v.status))
}

export function useVehicles() {
  const [vehicles, setVehicles] = useState<VehicleSnapshot[]>([])
  const [mode, setMode] = useState<'connecting' | 'live' | 'polling'>(() => typeof EventSource === 'undefined' ? 'polling' : 'connecting')
  const [error, setError] = useState<string | null>(null)
  const [now, setNow] = useState(Date.now)

  useEffect(() => {
    let active = true
    let live = false
    let generation = 0
    let source: EventSource | undefined
    let controller: AbortController | undefined
    let pollTimer: ReturnType<typeof setTimeout> | undefined
    let retryTimer: ReturnType<typeof setTimeout> | undefined
    let connectTimer: ReturnType<typeof setTimeout> | undefined
    const ageTimer = setInterval(() => setNow(Date.now()), 1000)

    async function poll() {
      if (!active || live) return
      const requestGeneration = generation
      const request = new AbortController()
      controller = request
      // Race the timeout too: a transport that ignores abort cannot stall recovery.
      let timeout: ReturnType<typeof setTimeout> | undefined
      try {
        const list = await Promise.race([
          api.vehicles(request.signal),
          new Promise<never>((_, reject) => {
            timeout = setTimeout(() => { request.abort(); reject(new Error('timeout')) }, 10000)
          }),
        ])
        if (!active || live || requestGeneration !== generation) return
        if (!Array.isArray(list) || !list.every(isVehicle)) throw new Error('invalid vehicles')
        setVehicles([...new Map(list.map((v) => [v.vehicle_id, v])).values()])
        setError(null)
      } catch {
        if (active && !live && requestGeneration === generation) setError('Não foi possível atualizar os autocarros. A tentar novamente.')
      } finally {
        clearTimeout(timeout)
        if (controller === request) controller = undefined
        if (active && !live && requestGeneration === generation) pollTimer = setTimeout(poll, 3000)
      }
    }

    function fallback() {
      if (!active) return
      source?.close()
      source = undefined
      clearTimeout(connectTimer)
      live = false
      generation++
      controller?.abort()
      clearTimeout(pollTimer)
      setMode('polling')
      void poll()
      clearTimeout(retryTimer)
      retryTimer = setTimeout(connect, 30000)
    }

    function connect() {
      if (!active || typeof EventSource === 'undefined') return
      try {
        const connection = new EventSource('/api/v1/live')
        source = connection
        let snapshotReceived = false
        connectTimer = setTimeout(fallback, 10000)
        connection.addEventListener('snapshot', (event) => {
          if (!active || source !== connection) return
          try {
            const data: unknown = JSON.parse((event as MessageEvent).data)
            const list = (data as { vehicles?: unknown })?.vehicles
            if (!Array.isArray(list) || !list.every(isVehicle)) throw new Error('invalid snapshot')
            snapshotReceived = true
            live = true
            generation++
            controller?.abort()
            clearTimeout(pollTimer)
            clearTimeout(connectTimer)
            setVehicles([...new Map(list.map((v) => [v.vehicle_id, v])).values()])
            setMode('live')
            setError(null)
          } catch { fallback() }
        })
        connection.addEventListener('vehicle', (event) => {
          if (!active || source !== connection) return
          try {
            const vehicle: unknown = JSON.parse((event as MessageEvent).data)
            if (!snapshotReceived || !isVehicle(vehicle)) throw new Error('invalid vehicle')
            setVehicles((previous) => [...previous.filter((v) => v.vehicle_id !== vehicle.vehicle_id), vehicle]
              .sort((a, b) => a.vehicle_id.localeCompare(b.vehicle_id)))
          } catch { fallback() }
        })
        // 501, 503, network loss: close even a permanently failed EventSource and
        // retry explicitly. Each reconnection must receive a fresh snapshot.
        connection.onerror = () => { if (source === connection) fallback() }
      } catch { fallback() }
    }

    void poll()
    connect()
    return () => {
      active = false
      generation++
      source?.close()
      controller?.abort()
      clearTimeout(pollTimer)
      clearTimeout(retryTimer)
      clearTimeout(connectTimer)
      clearInterval(ageTimer)
    }
  }, [])

  return { vehicles: vehicles.map((v) => ({ ...v, stale: v.stale || now - Date.parse(v.recorded_at) > 30000 })), mode, error }
}
