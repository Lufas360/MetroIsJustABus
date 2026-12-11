// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import StationDepartures from './StationDepartures'

afterEach(() => { cleanup(); localStorage.clear(); vi.useRealTimers(); vi.unstubAllGlobals() })

it('shows a previous service day departure after midnight, excluding terminating and elapsed trips', async () => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-05T00:05:00Z'))
  const stop = { id: 'a', name: 'Origem', lines: ['L'], lat: 40, lon: -8 }
  const origin = { position: 1, stop_id: 'a', name: 'Origem' }
  const destination = { position: 2, stop_id: 'b', name: 'Destino' }
  vi.stubGlobal('fetch', async (path: string) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname.endsWith('/lines/L')) return Response.json({ id: 'L', code: 'L', variants: [
      { id: 'out', stops: [origin, destination] },
      { id: 'back', stops: [{ ...destination, position: 1 }, { ...origin, position: 2 }] },
    ] })
    const trip = (id: string, variant: string, position: number, at: string) => ({
      dated_trip_id: id, line_id: 'L', variant_id: variant,
      stop_times: [{ stop_id: 'a', position, expected_at: '2026-12-05T' + at + ':00Z' }],
    })
    return Response.json({ service_date: url.searchParams.get('date'), availability: 'service', trips: url.searchParams.get('date') === '2026-12-04' ? [
      trip('ended', 'back', 2, '00:06'), trip('left', 'out', 1, '00:04'), trip('next', 'out', 1, '00:07'),
    ] : [] })
  })
  render(<StationDepartures stops={[stop]} />)
  fireEvent.change(screen.getByLabelText('Paragem de partida'), { target: { value: 'a' } })
  expect((await screen.findByRole('list')).children).toHaveLength(1)
  expect(screen.getByText('00:07')).toBeTruthy()
  expect(screen.getByRole('link', { name: /Ver horário/ }).getAttribute('href')).toBe('/network?line=L&variant=out&stop=a&date=2026-12-04')
})

it('distinguishes both Lisbon 01:30 departures and preserves their service-date links', async () => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-10-25T00:00:00Z'))
  const stop = { id: 'a', name: 'Origem', lines: ['L'], lat: 40, lon: -8 }
  vi.stubGlobal('fetch', async (path: string) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname.endsWith('/lines/L')) return Response.json({ id: 'L', code: 'L', variants: [
      { id: 'out', stops: [{ position: 1 }, { position: 2, name: 'Destino' }] },
    ] })
    const date = url.searchParams.get('date')
    return Response.json({ service_date: date, availability: 'service',
      trips: date === '2026-10-24' ? ['01:30', '00:30'].map((time, index) => ({
        dated_trip_id: 'trip-' + index, line_id: 'L', variant_id: 'out',
        stop_times: [{ stop_id: 'a', position: 1, expected_at: '2026-10-25T' + time + ':00Z' }],
      })) : [],
    })
  })
  render(<StationDepartures stops={[stop]} />)
  fireEvent.change(screen.getByLabelText('Paragem de partida'), { target: { value: 'a' } })
  expect((await screen.findByRole('list')).textContent).toContain('01:30 UTC+01:00')
  expect(screen.getByRole('list').textContent).toContain('01:30 UTC+00:00')
  expect(screen.getAllByRole('link', { name: /Ver horário/ }).map(link => link.getAttribute('href')))
    .toEqual(Array(2).fill('/network?line=L&variant=out&stop=a&date=2026-10-24'))
})
