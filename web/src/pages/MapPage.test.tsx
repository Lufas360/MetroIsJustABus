// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { networkGeometry } from './networkGeometry'
import MapPage from './MapPage'
import { api } from '../api/client'

vi.mock('../components/NetworkMap', () => ({ default: ({ network }: { network: ReturnType<typeof networkGeometry> }) =>
  <div data-testid="geometry">{JSON.stringify(network)}</div> }))
const lines = [
  { id: 'A', code: 'A', name: 'Linha A', color: '#0080FF' },
  { id: 'B', code: 'B', name: 'Linha B', color: '#FF0000' },
]
const details = lines.map((line) => ({ ...line, variants: [{ id: `${line.id}-out`, direction: 'outbound',
  origin_stop_id: 'p', destination_stop_id: 'q', shape: [[-8.4, 40], [-8.5, 41]],
  stops: [{ stop_id: 'p', name: 'Paragem', lat: 40, lon: -8.4, position: 1 }],
}] }))
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })
function server(handle?: (path: string, signal: AbortSignal) => Response | Promise<Response>) {
  const mock = vi.fn((path: string, init: RequestInit) => {
    if (path.endsWith('/vehicles')) return Promise.resolve(response({ message: 'unavailable' }, 503))
    if (path.endsWith('/sources')) return Promise.resolve(response({ snapshot_date: '2026-11-13', attributions: ['OpenStreetMap', 'AGIT'] }))
    return Promise.resolve(handle ? handle(path, init.signal as AbortSignal)
      : response(path.endsWith('/lines') ? lines : details.find((line) => path.endsWith(`/${line.id}`))))
  })
  vi.stubGlobal('fetch', mock)
  return mock
}
const mount = () => render(<MemoryRouter><MapPage /></MemoryRouter>)
const geometry = () => JSON.parse(screen.getByTestId('geometry').textContent!) as ReturnType<typeof networkGeometry>
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers() })

describe('map network controls (FR-01.3, NET-022)', () => {
  it('reports the missing shape while preserving other geometry and the affected stops', async () => {
    const withoutShape = {
      ...details[1],
      variants: [{ ...details[1].variants[0], shape: [], stops: [
        { stop_id: 'unmapped', name: 'Paragem sem traçado', lat: 41, lon: -8.7, position: 1 },
      ] }],
    }
    server((path) => response(path.endsWith('/lines') ? lines : path.endsWith('/A') ? details[0] : withoutShape))
    mount()
    await screen.findByText(/não têm traçado disponível/)
    expect(geometry().routes.features.map((route) => route.properties.lineId)).toEqual(['A'])
    expect(geometry().stops.features.map((stop) => stop.properties.stopId)).toEqual(['p', 'unmapped'])
  })

  it('shows stops immediately after choosing a line, opens departures inline and resets on line change', async () => {
    server()
    const request = vi.spyOn(api, 'stopTrips').mockResolvedValue({ service_date: '2026-11-14', day_type: 'saturday',
      availability: 'service', timetable: { kind: 'official', valid_from: '2026-01-01' }, trips: [{
        planned_trip_id: 't', dated_trip_id: 't@2026-11-14', line_id: 'A', variant_id: 'A-out', direction: 'outbound', timetable_kind: 'official',
        stop_times: [{ stop_id: 'p', name: 'Paragem', position: 1, expected_at: '2026-11-14T08:15:00Z', expected_local: '2026-11-14T08:15:00+00:00' }],
      }] })
    mount()
    const select = await screen.findByLabelText('Linha no mapa')
    fireEvent.change(select, { target: { value: 'A' } })
    const browser = screen.getByRole('region', { name: 'Paragens da linha selecionada' })
    expect(screen.getByRole('complementary', { name: 'Explorar a rede' }).contains(browser)).toBe(true)
    fireEvent.click(within(browser).getByRole('button', { name: 'Paragem' }))
    fireEvent.click(await screen.findByText('Ver chegadas e detalhes das passagens'))
    const times = await screen.findByRole('list', { name: 'Passagens previstas' })
    expect(times.textContent).toContain('Saída: 14/11/2026, 08:15:00')
    expect(request.mock.calls[0][0]).toBe('p')
    expect(screen.getByRole('heading', { name: 'Saídas de Paragem' })).toBeTruthy()
    fireEvent.change(select, { target: { value: 'B' } })
    expect(screen.queryByRole('heading', { name: 'Saídas de Paragem' })).toBeNull()
    expect(screen.queryByRole('list', { name: 'Passagens previstas' })).toBeNull()
    expect(request).toHaveBeenCalledTimes(1)
  })
  it('explains fallback, marker freshness and the signed vehicle delay', async () => {
    server()
    vi.spyOn(api, 'vehicles').mockResolvedValue([{ vehicle_id: 'bus-frontend', trip_id: 'trip', lat: 40, lon: -8,
      recorded_at: new Date().toISOString(), stale: false, status: 'breakdown', trip_known: true, delay_seconds: -90 }])
    mount()
    expect(await screen.findByText(/bus-frontend/)).toBeTruthy()
    expect(screen.getByText(/bus-frontend/).textContent).toContain('avariado · 1 min 30 s adiantado')
    expect(screen.getByText(/A consultar os autocarros periodicamente/)).toBeTruthy()
    expect(screen.getByText(/Os autocarros amarelos/)).toBeTruthy()
  })
  it('shows all lines, filters without refetching, preserves API colors and works despite vehicle outage', async () => {
    const mock = server()
    mount()
    const select = await screen.findByLabelText('Linha no mapa')
    expect(geometry().routes.features).toHaveLength(2)
    expect(geometry().stops.features).toHaveLength(1)
    const calls = mock.mock.calls.length
    fireEvent.change(select, { target: { value: 'B' } })
    expect(geometry().routes.features.map((route) => route.properties.lineId)).toEqual(['B'])
    const legend = screen.getByRole('list', { name: 'Legenda das linhas' })
    expect(within(legend).getAllByRole('listitem')).toHaveLength(2)
    expect((legend.querySelector('[data-selected="true"] .line-color') as HTMLElement).style.backgroundColor).toBe('rgb(255, 0, 0)')
    fireEvent.change(select, { target: { value: '' } })
    expect(geometry().routes.features).toHaveLength(2)
    expect(mock.mock.calls).toHaveLength(calls)
    expect(screen.getByText('AGIT')).toBeTruthy()
    fireEvent.click(screen.getByText('Autocarros em circulação'))
    expect(screen.getByRole('alert').textContent).toContain('autocarros indisponíveis')
    expect(screen.getByRole('link', { name: 'Consultar paragens e horários' }).getAttribute('href')).toBe('/network')
  })

  it('does not show a partial network as complete after a detail fails, and recovers on retry', async () => {
    let failed = true
    server((path) => response(path.endsWith('/lines') ? lines : details[0], path.endsWith('/B') && failed ? 503 : 200))
    mount()
    const region = screen.getByRole('region', { name: 'Linhas no mapa' })
    await within(region).findByRole('alert')
    expect(geometry().routes.features).toHaveLength(0)
    expect(screen.queryByText('Não há linhas disponíveis.')).toBeNull()
    failed = false
    fireEvent.click(within(region).getByRole('button', { name: 'Tentar novamente' }))
    await screen.findByLabelText('Linha no mapa')
    expect(geometry().routes.features).toHaveLength(2)
  })

  it('distinguishes an empty network from failed requests', async () => {
    server(() => response([]))
    mount()
    expect(await screen.findByText('Não há linhas disponíveis.')).toBeTruthy()
    expect(geometry().bounds).toBeNull()
  })

  it('aborts unfinished network requests on leaving the map', async () => {
    let signal: AbortSignal | undefined
    server((_path, requestSignal) => { signal = requestSignal; return new Promise(() => {}) })
    const view = mount()
    expect(signal?.aborted).toBe(false)
    view.unmount()
    expect(signal?.aborted).toBe(true)
  })

  it('times out a stalled network query and supports retry', async () => {
    vi.useFakeTimers()
    server((_path, signal) => new Promise((_resolve, reject) => {
      signal.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')))
    }))
    mount()
    await act(async () => { await vi.advanceTimersByTimeAsync(10000) })
    const region = screen.getByRole('region', { name: 'Linhas no mapa' })
    expect(within(region).getByRole('alert').textContent).toContain('demorou demasiado')
    server()
    await act(async () => fireEvent.click(within(region).getByRole('button', { name: 'Tentar novamente' })))
    expect(geometry().routes.features).toHaveLength(2)
  })
})
it('draws just the selected variant when one line serves different termini', async () => {
  const branch = { ...details[0].variants[0], id: 'branch', shape: [[-8.4, 40], [-8.8, 42]] }
  server(path => response(path.endsWith('/lines') ? lines : path.endsWith('/A')
    ? { ...details[0], variants: [...details[0].variants, branch] } : details[1]))
  mount()
  fireEvent.change(await screen.findByLabelText('Linha no mapa'), { target: { value: 'A' } })
  expect(geometry().bounds).toEqual([-8.5, 40, -8.4, 41])
  fireEvent.change(screen.getByLabelText('Percurso e sentido'), { target: { value: 'branch' } })
  expect(geometry().bounds).toEqual([-8.8, 40, -8.4, 42])
})

it('shows only occupancy for the current dated trip and vehicle from the live feed (FR-29)', async () => {
  class MapStream extends EventTarget {
    static latest: MapStream
    constructor() { super(); MapStream.latest = this }
    close() {}
    emit(type: string, value: unknown) {
      this.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(value) }))
    }
  }
  vi.stubGlobal('EventSource', MapStream)
  server()
  mount()
  await screen.findByLabelText('Linha no mapa')
  const vehicle = { vehicle_id: 'bus-a', trip_id: 'trip@2026-11-14', lat: 40, lon: -8.4,
    recorded_at: '2026-11-14T12:00:00Z', stale: false }
  const trip = { dated_trip_id: vehicle.trip_id, vehicle_id: vehicle.vehicle_id }
  const feed = MapStream.latest
  act(() => feed.emit('snapshot', { vehicles: [vehicle], trips: [{ ...trip, occupancy_level: 'low' }] }))
  expect(screen.getByText('· Ocupação baixa')).toBeTruthy()
  act(() => feed.emit('trip', { ...trip, occupancy_level: 'medium' }))
  expect(screen.getByText('· Ocupação média')).toBeTruthy()
  act(() => feed.emit('trip', { ...trip, dated_trip_id: 'trip@2026-11-15', occupancy_level: 'full' }))
  expect(screen.getByText('· Ocupação média')).toBeTruthy()
  expect(screen.queryByText('· Ocupação elevada')).toBeNull()
  act(() => feed.emit('trip', { ...trip, vehicle_id: 'replacement', occupancy_level: 'full' }))
  expect(screen.queryByText(/· Ocupação/)).toBeNull()
  act(() => feed.emit('trip', { ...trip, occupancy_level: 'full' }))
  expect(screen.getByText('· Ocupação elevada')).toBeTruthy()
  act(() => feed.emit('trip_ended', { dated_trip_id: trip.dated_trip_id }))
  expect(screen.queryByText(/· Ocupação/)).toBeNull()
  expect(screen.getByLabelText('Linha no mapa')).toBeTruthy()
})
