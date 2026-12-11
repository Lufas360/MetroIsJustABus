// @vitest-environment jsdom
import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from './client'
import type { VehicleSnapshot } from './types'
import { useVehicles } from './useVehicles'

class Stream {
  static instances: Stream[] = []
  listeners = new Map<string, (event: MessageEvent) => void>()
  onerror?: () => void
  close = vi.fn()
  constructor(public url: string) { Stream.instances.push(this) }
  addEventListener(name: string, handler: (event: MessageEvent) => void) { this.listeners.set(name, handler) }
  emit(name: string, data: unknown) { this.listeners.get(name)?.(new MessageEvent(name, { data: JSON.stringify(data) })) }
}
const vehicle = (id = 'bus', extra: Partial<VehicleSnapshot> = {}): VehicleSnapshot => ({
  vehicle_id: id, trip_id: 'trip@2026-11-14', lat: 40.2, lon: -8.4,
  recorded_at: '2026-11-14T12:00:00Z', stale: false, ...extra,
})
beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-11-14T12:00:00Z'))
  Stream.instances = []
  vi.stubGlobal('EventSource', Stream)
})
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers() })
const flush = () => act(async () => { await Promise.resolve() })

describe('vehicle transport (FR-13, FR-15, NFR-03)', () => {
  it('replaces snapshots, upserts duplicates and updates delay without a new position', async () => {
    const poll = vi.spyOn(api, 'vehicles').mockResolvedValue([vehicle('old')])
    const { result } = renderHook(useVehicles)
    await flush()
    const stream = Stream.instances[0]
    expect(stream.url).toBe('/api/v1/live')
    act(() => stream.emit('snapshot', { vehicles: [vehicle()], trips: [] }))
    expect(result.current.mode).toBe('live')
    act(() => {
      stream.emit('vehicle', vehicle('bus', { delay_seconds: -90 }))
      stream.emit('vehicle', vehicle('bus', { delay_seconds: -90 }))
    })
    expect(result.current.vehicles).toHaveLength(1)
    expect(result.current.vehicles[0].delay_seconds).toBe(-90)
    await act(async () => { await vi.advanceTimersByTimeAsync(5000) })
    expect(poll).toHaveBeenCalledTimes(1)
    act(() => stream.emit('snapshot', { vehicles: [], trips: [] }))
    expect(result.current.vehicles).toEqual([])
  })

  it('does not let an obsolete poll overwrite a newer snapshot', async () => {
    let finish!: (list: VehicleSnapshot[]) => void
    vi.spyOn(api, 'vehicles').mockImplementation(() => new Promise((resolve) => { finish = resolve }))
    const { result } = renderHook(useVehicles)
    act(() => Stream.instances[0].emit('snapshot', { vehicles: [vehicle('new')] }))
    await act(async () => finish([vehicle('old')]))
    expect(result.current.vehicles[0].vehicle_id).toBe('new')
  })

  it('falls back on stream errors (including 501/503), retries and waits for a fresh snapshot', async () => {
    const poll = vi.spyOn(api, 'vehicles').mockResolvedValue([vehicle('polled')])
    const { result } = renderHook(useVehicles)
    await flush()
    const first = Stream.instances[0]
    act(() => first.emit('snapshot', { vehicles: [vehicle()] }))
    await act(async () => first.onerror!())
    expect(first.close).toHaveBeenCalled()
    expect(result.current.mode).toBe('polling')
    expect(result.current.vehicles[0].vehicle_id).toBe('polled')
    await act(async () => { await vi.advanceTimersByTimeAsync(30000) })
    expect(Stream.instances).toHaveLength(2)
    const second = Stream.instances[1]
    act(() => first.emit('snapshot', { vehicles: [vehicle('obsolete')] }))
    expect(result.current.mode).toBe('polling')
    act(() => second.emit('snapshot', { vehicles: [vehicle('recovered')] }))
    expect(result.current.vehicles[0].vehicle_id).toBe('recovered')
    expect(result.current.mode).toBe('live')
    const calls = poll.mock.calls.length
    await act(async () => { await vi.advanceTimersByTimeAsync(3000) })
    expect(poll).toHaveBeenCalledTimes(calls)
  })

  it.each([-3600000, 3600000])('uses server freshness despite browser clock offset %s', async (offset) => {
    vi.setSystemTime(new Date(Date.parse('2026-11-14T12:00:00Z') + offset))
    vi.spyOn(api, 'vehicles').mockResolvedValue([vehicle()])
    const { result } = renderHook(useVehicles)
    await flush()
    expect(result.current.vehicles[0].stale).toBe(false)
    const stream = Stream.instances[0]
    act(() => stream.emit('snapshot', { vehicles: [vehicle()] }))
    await act(async () => { await vi.advanceTimersByTimeAsync(40000) })
    expect(result.current.vehicles[0].stale).toBe(false)
    // A stale-only event can retain the same position timestamp.
    act(() => stream.emit('vehicle', vehicle('bus', { stale: true })))
    expect(result.current.vehicles[0].stale).toBe(true)
    act(() => stream.emit('vehicle', vehicle()))
    expect(result.current.vehicles[0].stale).toBe(false)
    vi.setSystemTime(new Date('2030-01-01T00:00:00Z'))
    await act(async () => { await vi.advanceTimersByTimeAsync(1000) })
    expect(result.current.vehicles[0].stale).toBe(false)
  })

  it('preserves server stale during failed fallback and accepts polling recovery', async () => {
    const poll = vi.spyOn(api, 'vehicles').mockResolvedValue([])
    const { result } = renderHook(useVehicles)
    await flush()
    act(() => Stream.instances[0].emit('snapshot', { vehicles: [vehicle('bus', { stale: true })] }))
    poll.mockRejectedValueOnce(new Error('offline'))
    await act(async () => Stream.instances[0].onerror!())
    expect(result.current.error).toBeTruthy()
    expect(result.current.vehicles[0].stale).toBe(true)
    poll.mockResolvedValue([vehicle()])
    await act(async () => { await vi.advanceTimersByTimeAsync(3000) })
    expect(result.current.error).toBeNull()
    expect(result.current.vehicles[0].stale).toBe(false)
  })

  it('bounds stalled polls, reports errors, recovers and cleans up on unmount', async () => {
    vi.stubGlobal('EventSource', undefined)
    const poll = vi.spyOn(api, 'vehicles').mockImplementationOnce(() => new Promise(() => {}))
      .mockResolvedValue([vehicle()])
    const { result, unmount } = renderHook(useVehicles)
    const initialSignal = poll.mock.calls[0][0]!
    await act(async () => { await vi.advanceTimersByTimeAsync(10000) })
    expect(initialSignal.aborted).toBe(true)
    expect(result.current.error).toBeTruthy()
    expect(result.current.mode).toBe('polling')
    await act(async () => { await vi.advanceTimersByTimeAsync(3000) })
    expect(result.current.error).toBeNull()
    unmount()
    const calls = poll.mock.calls.length
    await act(async () => { await vi.advanceTimersByTimeAsync(60000) })
    expect(poll).toHaveBeenCalledTimes(calls)
    expect(Stream.instances).toHaveLength(0)
  })

  it('closes the stream and aborts the pending poll when leaving the map', async () => {
    const poll = vi.spyOn(api, 'vehicles').mockImplementation(() => new Promise(() => {}))
    const { unmount } = renderHook(useVehicles)
    const signal = poll.mock.calls[0][0]!
    unmount()
    expect(signal.aborted).toBe(true)
    expect(Stream.instances[0].close).toHaveBeenCalledTimes(1)
    await act(async () => { await vi.advanceTimersByTimeAsync(60000) })
    expect(Stream.instances).toHaveLength(1)
    expect(poll).toHaveBeenCalledTimes(1)
  })

  it.each(['snapshot', 'vehicle'])('rejects malformed %s and falls back', async (name) => {
    vi.spyOn(api, 'vehicles').mockResolvedValue([])
    const { result } = renderHook(useVehicles)
    act(() => Stream.instances[0].emit(name, { vehicles: [{ lat: 'invalid' }] }))
    await flush()
    expect(result.current.mode).toBe('polling')
    expect(result.current.vehicles).toEqual([])
  })
})

it('associates occupancy with the current trip and vehicle, and clears ended trips', async () => {
  vi.spyOn(api, 'vehicles').mockResolvedValue([vehicle()])
  const { result } = renderHook(useVehicles)
  const stream = Stream.instances[0]
  const trip = { dated_trip_id: 'trip@2026-11-14', vehicle_id: 'bus' }
  act(() => stream.emit('snapshot', { vehicles: [vehicle()], trips: [{ ...trip, occupancy_level: 'low' }] }))
  expect(result.current.trips.get(trip.dated_trip_id)?.occupancy_level).toBe('low')
  act(() => stream.emit('trip', { ...trip, vehicle_id: 'new', occupancy_level: 'full' }))
  expect(result.current.trips.get(trip.dated_trip_id)).toMatchObject({ vehicle_id: 'new', occupancy_level: 'full' })
  for (const payload of [trip, { ...trip, occupancy_level: null }, { ...trip, occupancy_level: 'invalid' }]) {
    act(() => stream.emit('trip', payload))
    expect(result.current.trips.get(trip.dated_trip_id)?.occupancy_level).toBeNull()
  }
  act(() => stream.emit('trip_ended', { dated_trip_id: trip.dated_trip_id }))
  expect(result.current.trips.size).toBe(0)
  await flush()
})

it('preserves vehicle polling on occupancy failure and ignores a late fallback after reconnect', async () => {
  vi.spyOn(api, 'vehicles').mockResolvedValue([vehicle('polled')])
  let finish!: (value: unknown) => void
  const fallbackTrips = vi.spyOn(api, 'liveTrips').mockRejectedValueOnce(new Error('offline'))
    .mockImplementation(() => new Promise(resolve => { finish = resolve }))
  const { result } = renderHook(useVehicles)
  const first = Stream.instances[0]
  const trip = { dated_trip_id: 'trip@2026-11-14', vehicle_id: 'polled' }
  act(() => first.emit('snapshot', { vehicles: [vehicle()], trips: [{ ...trip, occupancy_level: 'low' }] }))
  await act(async () => first.onerror!())
  expect(result.current.trips.size).toBe(0)
  expect(result.current.vehicles[0].vehicle_id).toBe('polled')
  expect(result.current.error).toBeNull()
  await act(async () => { await vi.advanceTimersByTimeAsync(30000) })
  expect(fallbackTrips).toHaveBeenCalled()
  const second = Stream.instances[1]
  act(() => second.emit('snapshot', { vehicles: [vehicle('polled')], trips: [{ ...trip, occupancy_level: 'medium' }] }))
  await act(async () => finish([{ ...trip, occupancy_level: 'full' }]))
  act(() => first.emit('trip', { ...trip, occupancy_level: 'full' }))
  expect(result.current.trips.get(trip.dated_trip_id)?.occupancy_level).toBe('medium')
})
