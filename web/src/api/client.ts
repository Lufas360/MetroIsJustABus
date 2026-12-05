import type { ApiError, LineDetail, LineSummary, LiveTripOccupancy, NetworkSources, StopSummary, TripsAnswer, VehicleSnapshot } from './types'

export class ApiRequestError extends Error {
  readonly status: number
  readonly body?: ApiError

  constructor(status: number, body?: ApiError) {
    super(body?.message ?? `Request failed with ${status}`)
    this.status = status
    this.body = body
  }
}

async function get<T>(path: string, signal?: AbortSignal): Promise<T> {
  const response = await fetch(path, { headers: { Accept: 'application/json' }, signal })
  if (!response.ok) {
    const body = (await response.json().catch(() => undefined)) as ApiError | undefined
    throw new ApiRequestError(response.status, body)
  }
  return (await response.json()) as T
}

export const api = {
  lines: (signal?: AbortSignal) => get<LineSummary[]>('/api/v1/lines', signal),
  stops: (signal?: AbortSignal) => get<StopSummary[]>('/api/v1/stops', signal),
  line: (id: string, signal?: AbortSignal) =>
    get<LineDetail>(`/api/v1/lines/${encodeURIComponent(id)}`, signal),
  networkSources: (signal?: AbortSignal) =>
    get<NetworkSources>('/api/v1/network/sources', signal),
  stopTrips: (stop: string, date: string, signal?: AbortSignal) =>
    get<TripsAnswer>(`/api/v1/trips?${new URLSearchParams({ stop, date })}`, signal),
  lineTrips: (line: string, date: string, signal?: AbortSignal) =>
    get<TripsAnswer>(`/api/v1/trips?${new URLSearchParams({ line, date })}`, signal),
  liveTripOccupancy: (signal: AbortSignal) => get<LiveTripOccupancy[]>('/api/v1/live/trips', signal),
  vehicles: (signal?: AbortSignal) => get<VehicleSnapshot[]>('/api/v1/vehicles', signal),
}
