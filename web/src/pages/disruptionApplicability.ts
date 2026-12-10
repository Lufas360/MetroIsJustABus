
import type { Disruption } from '../api/disruptions'
import type { ScheduledTrip } from '../api/types'
import { destinationTime } from '../api/stopTimes'

export function appliesToTrip(notice: Disruption, trip: ScheduledTrip): boolean {
  if (notice.dated_trip_id && notice.dated_trip_id !== trip.dated_trip_id) return false
  const from = Date.parse(notice.starts_at)
  const to = notice.ends_at === null ? Infinity : Date.parse(notice.ends_at)
  const calls = [...trip.stop_times].sort((a, b) => a.position - b.position)
  const first = calls[0]
  const last = calls.at(-1)
  if (!first || !last) return false
  const overlaps = Date.parse(first.expected_at) < to && Date.parse(destinationTime(last)) >= from
  return notice.scopes.some(scope => {
    if (scope.kind === 'trip') return overlaps && scope.id === trip.planned_trip_id
    if (scope.kind === 'line') return overlaps && scope.id === trip.line_id
    return calls.some(call => {
      const arrival = Date.parse(destinationTime(call))
      return call.stop_id === scope.id && arrival >= from && arrival < to
    })
  })
}

export function journeyAlerts(items: Disruption[], trip: ScheduledTrip) {
  return items.filter(item => (item.kind === 'cancellation' || item.kind === 'diversion') && appliesToTrip(item, trip))
}
