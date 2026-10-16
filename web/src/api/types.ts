// Mirrors crates/contracts/src/api.rs. Keep both in sync (NFR-02).

export interface ApiError {
  error: string
  message: string
  requirement?: string
}

export interface LineSummary {
  id: string
  code: string
  name: string
  color: string
}

export interface VehicleSnapshot {
  vehicle_id: string
  trip_id: string | null
  lat: number
  lon: number
  recorded_at: string
  /** No report for more than 30 s: show "position unknown" (FR-13). */
  stale: boolean
}
