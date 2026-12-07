// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, useNavigate } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import NetworkPage from './NetworkPage'
import { networkGeometry } from './networkGeometry'
import { scheduleHref } from './scheduleLinks'
import type { LineDetail } from '../api/types'

const line: LineDetail = { id: 'A&1', code: 'A', name: 'Linha A', color: '#008000', variants: [
  { id: 'out+1', direction: 'outbound', origin_stop_id: 'start&1', destination_stop_id: 'end', shape: [],
    stops: [{ stop_id: 'start&1', name: 'Início', position: 1, lat: 40, lon: -8 },
      { stop_id: 'end', name: 'Fim', position: 2, lat: 41, lon: -7 }] },
  { id: 'back', direction: 'inbound', origin_stop_id: 'end', destination_stop_id: 'end', shape: [],
    stops: [{ stop_id: 'end', name: 'Fim', position: 1, lat: 41, lon: -7 }] },
] }
const initial = { lineId: line.id, variantId: 'out+1', stopId: 'start&1' }
const reply = (data: unknown, status = 200) => new Response(JSON.stringify(data), { status })
function server() {
  const mock = vi.fn((path: string) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname.endsWith('/sources')) return Promise.resolve(reply({ snapshot_date: '2026-11-13', attributions: ['AGIT'] }))
    if (url.pathname === '/api/v1/lines') return Promise.resolve(reply([line]))
    if (url.pathname.startsWith('/api/v1/lines/')) return Promise.resolve(reply(line, decodeURIComponent(url.pathname.split('/').at(-1)!) === line.id ? 200 : 404))
    return Promise.resolve(reply({ service_date: url.searchParams.get('date'), day_type: 'working_day', availability: 'no_service', timetable: null, trips: [] }))
  })
  vi.stubGlobal('fetch', mock)
  return mock
}
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('map-to-schedule navigation (FR-01, FR-01.3)', () => {
  it('encodes identifiers and opens the requested line, variant and stop without further selection', async () => {
    const mock = server()
    const href = scheduleHref(initial)
    expect(new URL(href, 'http://localhost').searchParams.get('variant')).toBe('out+1')
    render(<MemoryRouter initialEntries={[href]}><NetworkPage /></MemoryRouter>)
    await screen.findByText('Não há viagens neste percurso e paragem para a data selecionada.')
    expect((screen.getByLabelText('Percurso e sentido') as HTMLSelectElement).value).toBe('out+1')
    expect(screen.getByRole('button', { name: 'Início' }).getAttribute('aria-expanded')).toBe('true')
    const tripCall = mock.mock.calls.find(([path]) => path.startsWith('/api/v1/trips?'))![0]
    expect(new URL(tripCall, 'http://localhost').searchParams.get('stop')).toBe('start&1')
    expect(screen.getByRole('button', { name: 'A — Linha A' }).getAttribute('aria-pressed')).toBe('true')
  })

  it.each(['variant', 'stop'])('rejects an incompatible %s in the URL and allows manual recovery', async (field) => {
    const mock = server()
    const href = scheduleHref({ ...initial, [field === 'variant' ? 'variantId' : 'stopId']: 'missing' })
    render(<MemoryRouter initialEntries={[href]}><NetworkPage /></MemoryRouter>)
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toContain(field === 'variant' ? 'percurso indicado' : 'paragem indicada')
    expect(mock.mock.calls.some(([path]) => path.startsWith('/api/v1/trips?'))).toBe(false)
    if (field === 'variant') fireEvent.change(screen.getByLabelText('Percurso e sentido'), { target: { value: 'out+1' } })
    fireEvent.click(screen.getByRole('button', { name: 'Início' }))
    expect(await screen.findByText('Não há viagens neste percurso e paragem para a data selecionada.')).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('handles an unknown line with the existing 404 state and recovers by selecting a known line', async () => {
    server()
    render(<MemoryRouter initialEntries={[scheduleHref({ ...initial, lineId: 'missing' })]}><NetworkPage /></MemoryRouter>)
    expect((await screen.findByRole('alert')).textContent).toContain('linha selecionada não foi encontrada')
    fireEvent.click(await screen.findByRole('button', { name: 'A — Linha A' }))
    const stop = await screen.findByRole('button', { name: 'Início' })
    expect(screen.queryByRole('alert')).toBeNull()
    expect(stop.getAttribute('aria-expanded')).toBe('false')
  })

  it('restores the selection when navigating between schedule URLs and back', async () => {
    server()
    function Navigation() {
      const navigate = useNavigate()
      return <><button onClick={() => navigate(scheduleHref({ ...initial, variantId: 'back', stopId: 'end' }))}>Outra ligação</button>
        <button onClick={() => navigate(-1)}>Voltar</button><NetworkPage /></>
    }
    render(<MemoryRouter initialEntries={[scheduleHref(initial)]}><Navigation /></MemoryRouter>)
    await screen.findByText('Não há viagens neste percurso e paragem para a data selecionada.')
    fireEvent.click(screen.getByRole('button', { name: 'Outra ligação' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Fim' }).getAttribute('aria-expanded')).toBe('true'))
    fireEvent.click(screen.getByRole('button', { name: 'Voltar' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Início' }).getAttribute('aria-expanded')).toBe('true'))
  })

  it('offers only the line/variant choices that serve the exact directional stop location', () => {
    const otherLine = { ...line, id: 'B', code: 'B', variants: [{ ...line.variants[0], id: 'B-out' }] }
    const geometry = networkGeometry([line, otherLine])
    const start = geometry.stops.features.find((stop) => stop.properties.stopId === 'start&1')!
    const links = JSON.parse(start.properties.scheduleLinks) as { label: string; href: string }[]
    expect(links).toHaveLength(2)
    expect(links.map((link) => new URL(link.href, 'http://localhost').searchParams.get('line'))).toEqual(['A&1', 'B'])
    expect(links[0].label).toBe('A — Início → Fim')
    expect(links.some((link) => new URL(link.href, 'http://localhost').searchParams.get('variant') === 'back')).toBe(false)
  })
})
