// Consumed frontend fields from existing contracts and optional owner handovers
// (#64, #65/#66). Optional additions do not require changes to the current backend.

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

// Consumed fields of crates/contracts/src/network.rs (network contract v1).
export interface VariantStop {
  position: number
  stop_id: string
  name: string
  lat: number
  lon: number
}

export interface LineVariant {
  id: string
  direction: 'outbound' | 'inbound'
  origin_stop_id: string
  destination_stop_id: string
  stops: VariantStop[]
  shape: [number, number][]
}

export interface LineDetail extends LineSummary {
  variants: LineVariant[]
}

export interface StopSummary {
  id: string
  name: string
  lat: number
  lon: number
  lines: string[]
}

// Only the fields displayed by this page; the API returns additional source metadata.
export interface NetworkSources {
  snapshot_date: string
  active_timetable: 'official' | 'derived'
  attributions: string[]
}

export interface ScheduledTrip {
  planned_trip_id: string
  dated_trip_id: string
  line_id: string
  variant_id: string
  direction: 'outbound' | 'inbound'
  timetable_kind: 'official' | 'derived'
  stop_times: {
    position: number
    stop_id: string
    name: string
    // Optional additive arrival fields proposed by the 001 owner in #64.
    arrival_at?: string | null
    arrival_local?: string | null
    expected_local: string
    expected_at: string
  }[]
}

export interface TripsAnswer {
  service_date: string
  day_type: 'working_day' | 'saturday' | 'sunday_holiday'
  availability: 'service' | 'no_service' | 'no_timetable'
  timetable: { kind: 'official' | 'derived'; valid_from: string } | null
  trips: ScheduledTrip[]
}

export interface VehicleSnapshot {
  vehicle_id: string
  trip_id: string | null
  lat: number
  lon: number
  recorded_at: string
  /** No report for more than 30 s: show "position unknown" (FR-13). */
  stale: boolean
  status?: 'in_service' | 'breakdown' | 'out_of_service' | null
  trip_known?: boolean
  delay_seconds?: number | null
}

// Existing 002 authentication contract; the server owns validity and permissions.
export interface AccountProfile {
  id: string
  email: string
  role: 'passenger' | 'operator' | 'admin'
}

export interface LoginAnswer {
  access_token: string
  token_type: 'Bearer'
  expires_in: number
}

export interface LiveTripOccupancy {
  dated_trip_id: string
  vehicle_id: string
  occupancy_level?: 'low' | 'medium' | 'full' | null
}
