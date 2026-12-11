
import { expect, it } from 'vitest'
import type { ScheduledTrip } from '../api/types'
import { appliesToTrip } from './disruptionApplicability'

const first = '2026-12-10T23:55:00Z'
const last = '2026-12-11T00:15:00Z'
const trip = {
  planned_trip_id: 'p', dated_trip_id: 'p@2026-12-10', line_id: 'U1', variant_id: 'v',
  direction: 'outbound', timetable_kind: 'official',
  stop_times: [
    { position: 1, stop_id: 'a', name: 'A', expected_at: first, expected_local: first },
    { position: 2, stop_id: 'b', name: 'B', expected_at: last, expected_local: last, arrival_at: '2026-12-11T00:10:00Z' },
  ],
} satisfies ScheduledTrip
const notice = { id: 'notice', kind: 'cancellation' as const, description: 'Alteração', starts_at: '2026-12-11T00:00:00Z',
  ends_at: null, dated_trip_id: trip.dated_trip_id, scopes: [{ kind: 'trip' as const, id: 'p' }] }

it('matches only the dated occurrence even when the period starts after midnight', () => {
  expect(appliesToTrip(notice, trip)).toBe(true)
  expect(appliesToTrip(notice, { ...trip, dated_trip_id: 'p@2026-12-11' })).toBe(false)
})

it('matches stop scope by arrival and rejects variants without the stop', () => {
  const diversion = { ...notice, kind: 'diversion' as const, dated_trip_id: null, ends_at: '2026-12-11T00:12:00Z',
    scopes: [{ kind: 'stop' as const, id: 'b' }] }
  expect(appliesToTrip(diversion, trip)).toBe(true)
  expect(appliesToTrip(diversion, { ...trip, stop_times: [trip.stop_times[0]] })).toBe(false)
  expect(appliesToTrip(diversion, { ...trip, stop_times: [trip.stop_times[0], { ...trip.stop_times[1], arrival_at: null }] })).toBe(false)
})
