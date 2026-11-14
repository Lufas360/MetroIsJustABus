import { describe, expect, it } from 'vitest'
import type { LineSummary, ScheduledTrip, StopSummary, TripsAnswer } from '../api/types'
import { directJourneys, findStop, sharedLines } from './directJourneys'

const line: LineSummary = { id: 'A', code: 'A', name: 'A', color: '#008000' }
const stop = (id: string, position: number, expected_at: string) => ({ stop_id: id, name: id, position, expected_at, expected_local: expected_at })
const trip = (id: string, stops: ScheduledTrip['stop_times'], lineId = 'A'): ScheduledTrip => ({
  planned_trip_id: id, dated_trip_id: `${id}@2026-11-13`, line_id: lineId, variant_id: 'out', direction: 'outbound', timetable_kind: 'official', stop_times: stops,
})
const answer = (trips: ScheduledTrip[], availability: TripsAnswer['availability'] = 'service'): TripsAnswer => ({
  service_date: '2026-11-13', day_type: 'working_day', availability, timetable: { kind: 'official', valid_from: '2026-01-01' }, trips,
})
const origin: StopSummary = { id: 'o', name: 'Coimbra B', lat: 40, lon: -8, lines: ['A', 'B'] }
const destination: StopSummary = { ...origin, id: 'd', name: 'Serpins', lines: ['B', 'C'] }

describe('direct journey matching (FR-01)', () => {



  it.each([undefined, null, '2026-11-14T00:05:00Z'])('uses arrival or falls back across midnight (%s)', (arrival_at) => {
    const selected = trip('arrival', [
      { ...stop('o', 1, '2026-11-13T23:50:00Z'), arrival_at: '2026-11-13T23:45:00Z' },
      { ...stop('d', 2, '2026-11-14T00:10:00Z'), arrival_at },
    ])
    const [found] = directJourneys([{ line, answer: answer([selected]) }], 'o', 'd')
    expect(found.durationSeconds).toBe(arrival_at ? 900 : 1200)
  })

  it('limits requests to lines serving both stops', () => {
    expect(sharedLines(['A', 'B', 'C'].map((id) => ({ ...line, id })), origin, destination).map((item) => item.id)).toEqual(['B'])
  })

  it('matches origin before destination by position even if arrays are not ordered', () => {
    const selected = trip('same', [stop('d', 2, '2026-11-13T09:00:00Z'), stop('o', 1, '2026-11-13T08:00:00Z')])
    const found = directJourneys([{ line, answer: answer([selected]) }], 'o', 'd')
    expect(found).toHaveLength(1)
    expect(found[0].trip.dated_trip_id).toBe(selected.dated_trip_id)
    expect(found[0].durationSeconds).toBe(3600)
  })

  it('never combines separate trips, reverse direction or another line', () => {
    const trips = [trip('only-origin', [stop('o', 1, '2026-11-13T08:00:00Z')]),
      trip('only-destination', [stop('d', 2, '2026-11-13T09:00:00Z')]),
      trip('reverse', [stop('d', 1, '2026-11-13T08:00:00Z'), stop('o', 2, '2026-11-13T09:00:00Z')]),
      trip('foreign-line', [stop('o', 1, '2026-11-13T08:00:00Z'), stop('d', 2, '2026-11-13T09:00:00Z')], 'B')]
    expect(directJourneys([{ line, answer: answer(trips) }], 'o', 'd')).toEqual([])
  })

  it('retains full instants across midnight and sorts options from multiple lines by departure', () => {
    const early = trip('early', [stop('o', 1, '2026-11-13T23:40:00Z'), stop('d', 2, '2026-11-14T00:10:00Z')], 'B')
    const late = trip('late', [stop('o', 1, '2026-11-13T23:50:00Z'), stop('d', 2, '2026-11-14T00:20:00Z')])
    const results = directJourneys([{ line, answer: answer([late]) }, { line: { ...line, id: 'B' }, answer: answer([early]) }], 'o', 'd')
    expect(results.map((item) => item.trip.planned_trip_id)).toEqual(['early', 'late'])
    expect(results.map((item) => item.durationSeconds)).toEqual([1800, 1800])
  })

  it('rejects same-stop searches, unavailable timetables and invalid negative intervals', () => {
    const invalid = trip('bad', [stop('o', 1, '2026-11-13T09:00:00Z'), stop('d', 2, '2026-11-13T08:00:00Z')])
    expect(directJourneys([{ line, answer: answer([invalid]) }], 'o', 'd')).toEqual([])
    expect(directJourneys([{ line, answer: answer([invalid], 'no_timetable') }], 'o', 'd')).toEqual([])
    expect(directJourneys([{ line, answer: answer([invalid]) }], 'o', 'o')).toEqual([])
  })

  it('uses the first later destination for each boarding occurrence in a looping trip', () => {
    const loop = trip('loop', [stop('o', 1, '2026-11-13T08:00:00Z'), stop('d', 2, '2026-11-13T08:10:00Z'),
      stop('o', 3, '2026-11-13T08:20:00Z'), stop('d', 4, '2026-11-13T08:30:00Z')])
    expect(directJourneys([{ line, answer: answer([loop]) }], 'o', 'd').map((item) => [item.origin.position, item.destination.position])).toEqual([[1, 2], [3, 4]])
  })

  it('matches full names without case/diacritic differences but refuses ambiguous or partial names', () => {
    const named = { ...origin, name: 'Lousã - Estação' }
    expect(findStop([named], '  LOUSA - estacao ')).toBe(named)
    expect(findStop([named], 'Lousã')).toBeUndefined()
    expect(findStop([named, { ...named, id: 'duplicate' }], named.name)).toBeUndefined()
  })
})
