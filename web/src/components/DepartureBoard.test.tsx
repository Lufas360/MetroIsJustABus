// @vitest-environment jsdom
import { render } from '@testing-library/react'
import { expect, it } from 'vitest'
import type { ScheduledTrip } from '../api/types'
import DepartureBoard from './DepartureBoard'

it('separates the repeated Lisbon hour and orders departures by instant (NFR-11)', () => {
  const instants = ['2026-10-25T01:15:00Z', '2026-10-25T00:45:00Z']
  const trips = instants.map((expected_at, i) => ({
    dated_trip_id: 'trip-' + i + '@2026-10-25',
    timetable_kind: 'official',
    stop_times: [{ stop_id: 'stop', position: 1, expected_at }],
  }) as ScheduledTrip)
  const { container } = render(<DepartureBoard trips={trips} stopId="stop" />)
  const rows = [...container.querySelectorAll('tbody tr')]
  expect(rows.map(row => row.querySelector('time')?.dateTime)).toEqual([...instants].reverse())
  expect(rows.map(row => row.querySelector('th')?.textContent)).toEqual([
    '25/10/202601 UTC+01:00', '01 UTC+00:00',
  ])
})

it('uses Lisbon civil time across the spring gap and after midnight (NFR-11)', () => {
  const cases = [
    { expected_at: '2026-03-29T00:55:00Z', title: '29/03/2026 00:55:00' },
    { expected_at: '2026-03-29T01:05:00Z', title: '29/03/2026 02:05:00' },
    { expected_at: '2026-07-01T23:30:00Z', title: '02/07/2026 00:30:00' },
  ]
  const trips = cases.map(({ expected_at }, i) => ({
    dated_trip_id: 'trip-' + i,
    timetable_kind: 'official',
    stop_times: [{ stop_id: 'stop', position: 1, expected_at }],
  }) as ScheduledTrip)
  const { container } = render(<DepartureBoard trips={trips} stopId="stop" />)
  const times = [...container.querySelectorAll('time')]
  expect(times.map(time => time.dateTime)).toEqual(cases.map(item => item.expected_at))
  expect(times.map(time => time.title.split(' · ')[0])).toEqual(cases.map(item => item.title))
})
