import type { ScheduledTrip } from './types'

type StopTime = ScheduledTrip['stop_times'][number]

// expected_* remains departure. Missing arrivals retain the provisional stop time.
export function destinationTime(stop: StopTime) {
  return stop.arrival_at ?? stop.expected_at
}
