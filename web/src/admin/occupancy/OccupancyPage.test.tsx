// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { AdminApiError, type AdminRequest } from '../api'
import OccupancyPage, { POLL_MS } from './OccupancyPage'

const trip = { dated_trip_id: 'T1@2026-12-07', line_id: 'S1', vehicle_id: 'bus-01', raw_count: 140, capacity: 136, seated: 54,
  level: 'full', out_of_range: true, flagged_counts: 2, last_recorded_at: '2026-12-07T10:00:00Z' }
const unknown = { ...trip, dated_trip_id: 'T2@2026-12-07', raw_count: null, capacity: null, seated: null, level: null,
  out_of_range: false, flagged_counts: 0, last_recorded_at: null }
const history = { dated_trip_id: trip.dated_trip_id, active: true, current_vehicle_id: 'bus-01', unmatched: [
  { vehicle_id: 'bus-09', stop_id: 'stop-z', boarded: 1, alighted: 0, recorded_at: '2026-12-07T09:00:00Z', sequence: 4, reason: 'unknown_stop' },
], buses: [{ vehicle_id: 'bus-01', capacity: 136, seated: 54, first_recorded_at: '2026-12-07T09:50:00Z', raw_count: 140, level: 'full',
  out_of_range: true, flagged_counts: 1, counts: [
    { stop_id: 'stop-a', boarded: 140, alighted: 0, count_after: 140, flagged: true, recorded_at: '2026-12-07T10:00:00Z', sequence: 1 }] }] }
const report = { service_date: '2026-12-07', line_id: 'S1', unattributed: [{ bus_id: 'bus-07', validations: 3 }],
  trips: [{ dated_trip_id: 'T1@2026-12-07', line_id: 'S1', boardings: 140, validated_journeys: 100, difference: 40 }] }

const request = vi.fn<(path: string) => Promise<unknown>>()
const flush = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms))
const live = () => request.mock.calls.filter(([path]) => path === '/api/v1/admin/occupancy').length

beforeEach(() => {
  vi.useFakeTimers({ now: new Date('2026-12-07T10:00:00Z') })
  request.mockImplementation(async path => path.includes('/report') ? report : path.includes('/trips/') ? history : [trip, unknown])
})
afterEach(() => { cleanup(); request.mockReset(); vi.useRealTimers() })
const open = async () => { render(<OccupancyPage request={request as AdminRequest} />); await flush() }

it('shows the raw count, capacity and sensor anomalies, and unknown instead of zero', async () => {
  await open()
  const [, first, second] = screen.getAllByRole('row')
  expect(within(first).getByText('140')).toBeTruthy()
  expect(within(first).getByText('136 (54 sentados)')).toBeTruthy()
  expect(within(first).getByText(/fora dos limites.*Anomalias: 2/)).toBeTruthy()
  expect(within(second).getByText('Desconhecido')).toBeTruthy()
})

it('polls, keeps the last values marked as possibly old on failure, and recovers', async () => {
  await open()
  request.mockRejectedValueOnce(new AdminApiError(503))
  await flush(POLL_MS)
  expect(screen.getByRole('alert').textContent).toContain('desatualizados')
  expect(screen.getByText('140')).toBeTruthy()
  await flush(POLL_MS)
  expect(screen.queryByRole('alert')).toBeNull()
  expect(live()).toBe(3)
})

it('drops the counts and stops asking when access is refused', async () => {
  await open()
  request.mockRejectedValueOnce(new AdminApiError(403))
  await flush(POLL_MS)
  expect(screen.queryByText('140')).toBeNull()
  await flush(POLL_MS * 3)
  expect(live()).toBe(2)
})

it('opens the counts of a trip with the unmatched ones apart, and explains a trip without any', async () => {
  await open()
  fireEvent.click(screen.getByLabelText('Ver contagens de T1@2026-12-07'))
  await flush()
  expect(request).toHaveBeenCalledWith('/api/v1/admin/occupancy/trips/T1%402026-12-07', expect.anything())
  expect(screen.getByText('Anomalia')).toBeTruthy()
  expect(screen.getByText('unknown_stop')).toBeTruthy()
  request.mockRejectedValueOnce(new AdminApiError(404))
  fireEvent.change(screen.getByLabelText('Identificador da viagem'), { target: { value: 'nope' } })
  fireEvent.click(screen.getByText('Consultar viagem'))
  await flush()
  expect(screen.getByText('Não há contagens guardadas para esta viagem.')).toBeTruthy()
})

it('compares boardings with validations only when asked', async () => {
  await open()
  expect(request.mock.calls.some(([path]) => path.includes('/report'))).toBe(false)
  fireEvent.change(screen.getByLabelText('Linha (opcional)'), { target: { value: 'S1' } })
  fireEvent.click(screen.getByText('Comparar'))
  await flush()
  expect(request).toHaveBeenLastCalledWith('/api/v1/admin/occupancy/report?date=2026-12-07&line=S1', expect.anything())
  expect(screen.getByText('40')).toBeTruthy()
  expect(screen.getByText('bus-07')).toBeTruthy()
})
