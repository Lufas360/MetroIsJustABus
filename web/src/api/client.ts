import type { ApiError, LineSummary, VehicleSnapshot } from './types'

export class ApiRequestError extends Error {
  readonly status: number
  readonly body?: ApiError

  constructor(status: number, body?: ApiError) {
    super(body?.message ?? `Request failed with ${status}`)
    this.status = status
    this.body = body
  }
}

async function get<T>(path: string): Promise<T> {
  const response = await fetch(path, { headers: { Accept: 'application/json' } })
  if (!response.ok) {
    const body = (await response.json().catch(() => undefined)) as ApiError | undefined
    throw new ApiRequestError(response.status, body)
  }
  return (await response.json()) as T
}

export const api = {
  lines: () => get<LineSummary[]>('/api/v1/lines'),
  vehicles: () => get<VehicleSnapshot[]>('/api/v1/vehicles'),
}
