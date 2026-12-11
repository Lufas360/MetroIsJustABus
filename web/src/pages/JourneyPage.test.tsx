// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import JourneyPage from './JourneyPage'

const lines = [{ id: 'A & 1', code: 'A', name: 'Linha A', color: '#008000' }, { id: 'B', code: 'B', name: 'Linha B', color: '#FF0000' }]
const stops = [{ id: 'o', name: 'Origem', lat: 40, lon: -8, lines: lines.map((line) => line.id) },
  { id: 'd', name: 'Destino', lat: 40, lon: -8, lines: lines.map((line) => line.id) },
  { id: 'isolated', name: 'Isolada', lat: 40, lon: -8, lines: [] }]
function answer(lineId: string) {
  return { service_date: '2026-07-01', day_type: 'working_day', availability: 'service', timetable: { kind: 'official', valid_from: '2026-01-01' }, trips: [{
    planned_trip_id: `trip-${lineId}`, dated_trip_id: `trip-${lineId}@2026-07-01`, line_id: lineId, variant_id: 'out', direction: 'outbound', timetable_kind: lineId === 'B' ? 'derived' : 'official',
    stop_times: [{ stop_id: 'o', name: 'Origem', position: 1, expected_at: '2026-07-01T22:30:00Z', expected_local: '2026-07-01T23:30:00+01:00' },
      { stop_id: 'd', name: 'Destino', position: 2, expected_at: '2026-07-01T23:40:00Z', expected_local: '2026-07-02T00:40:00+01:00' }],
  }] }
}
const reply = (data: unknown, status = 200) => new Response(JSON.stringify(data), { status })
function server(handle: (url: URL, signal: AbortSignal) => Response | Promise<Response> = (url) => reply(answer(url.searchParams.get('line')!)), catalog = stops) {
  const mock = vi.fn((path: string, init: RequestInit) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname.endsWith('/sources')) return Promise.resolve(reply({ snapshot_date: '2026-11-13', attributions: ['AGIT'] }))
    if (url.pathname.endsWith('/stops')) return Promise.resolve(reply(catalog))
    if (url.pathname.endsWith('/lines')) return Promise.resolve(reply(lines))
    return Promise.resolve(handle(url, init.signal as AbortSignal))
  })
  vi.stubGlobal('fetch', mock)
  return mock
}
async function choose(origin = 'Origem', destination = 'Destino') {
  render(<JourneyPage />)
  fireEvent.change(await screen.findByLabelText('Paragem de origem'), { target: { value: origin } })
  fireEvent.change(screen.getByLabelText('Paragem de destino'), { target: { value: destination } })
  fireEvent.change(screen.getByLabelText('Data da viagem'), { target: { value: '2026-07-01' } })
  fireEvent.click(screen.getByRole('button', { name: 'Ver viagens' }))
}
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.useRealTimers() })

describe('direct journey search UI (FR-01, NFR-11)', () => {
  it('marks only applicable notices and keeps journeys visible with a stale feed', async () => {
    const period = { starts_at: '2026-07-01T22:00:00Z', ends_at: '2026-07-02T00:00:00Z' }
    server(url => url.pathname.endsWith('/disruptions') ? reply({
      next_cursor: null, automatic_may_be_out_of_date: true, items: [
        { ...period, id: 'cancel', kind: 'cancellation', dated_trip_id: 'trip-A & 1@2026-07-01',
          scopes: [{ kind: 'trip', id: 'trip-A & 1' }], description: 'Supressão confirmada' },
        { ...period, id: 'wrong', kind: 'cancellation', dated_trip_id: 'trip-B@2026-07-02',
          scopes: [{ kind: 'trip', id: 'trip-B' }], description: 'Apenas amanhã' },
        { ...period, id: 'divert', kind: 'diversion', dated_trip_id: null,
          scopes: [{ kind: 'stop', id: 'd' }], description: 'Percurso alternativo' },
        { ...period, id: 'skipped', kind: 'diversion', dated_trip_id: null,
          scopes: [{ kind: 'stop', id: 'isolated' }], description: 'Paragem fora do percurso' },
      ],
    }) : reply(answer(url.searchParams.get('line')!)))
    await choose()
    const journeys = within(await screen.findByRole('list', { name: 'Viagens diretas' }))
    expect(await journeys.findByText(/Supressão confirmada/)).toBeTruthy()
    expect(journeys.getAllByText(/Percurso alternativo/)).toHaveLength(2)
    expect(journeys.queryByText(/Apenas amanhã|Paragem fora do percurso/)).toBeNull()
    expect(screen.getByText(/perturbações automáticas podem estar desatualizadas/i)).toBeTruthy()
  })




  it('keeps scheduled journeys through a disruption timeout and clears stale notices on empty refresh', async () => {
    const timeout = new AbortController()
    const originalTimeout = AbortSignal.timeout.bind(AbortSignal)
    const timeoutSpy = vi.spyOn(AbortSignal, 'timeout').mockImplementation(ms =>
      ms === 10_000 ? timeout.signal : originalTimeout(ms))
    let feedCalls = 0
    const page = (items: unknown[]) => reply({ items, next_cursor: null, automatic_may_be_out_of_date: false })
    server((url, signal) => {
      if (!url.pathname.endsWith('/disruptions')) return reply(answer(url.searchParams.get('line')!))
      feedCalls++
      if (feedCalls === 1) return page([{
        id: 'temporary', kind: 'cancellation', dated_trip_id: 'trip-A & 1@2026-07-01',
        scopes: [{ kind: 'trip', id: 'trip-A & 1' }], description: 'Supressão temporária',
        starts_at: '2026-07-01T22:00:00Z', ends_at: null,
      }])
      if (feedCalls === 2) return new Promise((_, reject) => {
        signal.addEventListener('abort', () => reject(signal.reason), { once: true })
      })
      return page([])
    })
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      // Flush the initial catalogue, then drive the poll timers explicitly.
      render(<JourneyPage />)
      await act(async () => {})
      fireEvent.change(screen.getByLabelText('Paragem de origem'), { target: { value: 'Origem' } })
      fireEvent.change(screen.getByLabelText('Paragem de destino'), { target: { value: 'Destino' } })
      fireEvent.change(screen.getByLabelText('Data da viagem'), { target: { value: '2026-07-01' } })
      fireEvent.click(screen.getByRole('button', { name: 'Ver viagens' }))
      await act(async () => {})
      expect(screen.getByText(/Supressão temporária/)).toBeTruthy()
      await act(async () => { await vi.advanceTimersByTimeAsync(30_000) })
      await act(async () => { timeout.abort(new DOMException('Timed out', 'TimeoutError')) })
      expect(screen.getByText(/Não foi possível atualizar os avisos/)).toBeTruthy()
      expect(screen.getByRole('list', { name: 'Viagens diretas' }).children).toHaveLength(2)
      expect(screen.getByText(/Supressão temporária/)).toBeTruthy()
      timeoutSpy.mockRestore()
      await act(async () => { await vi.advanceTimersByTimeAsync(30_000) })
      expect(feedCalls).toBe(3)
      expect(screen.queryByText(/Supressão temporária|Não foi possível atualizar os avisos/)).toBeNull()
      expect(screen.getByRole('list', { name: 'Viagens diretas' }).children).toHaveLength(2)
    } finally {
      timeoutSpy.mockRestore()
    }
  })

  it('shows a supplied arrival and computes the interval from origin departure', async () => {
    server((url) => {
      const data = answer(url.searchParams.get('line')!)
      Object.assign(data.trips[0].stop_times[1], { arrival_at: '2026-07-01T23:35:00Z', arrival_local: '2026-07-02T00:35:00+01:00' })
      return reply(data)
    })
    await choose()
    const list = await screen.findByRole('list', { name: 'Viagens diretas' })
    expect(within(list).getAllByText('Chegada ao destino')).toHaveLength(2)
    expect(within(list).getAllByText('00:35')).toHaveLength(2)
    expect(list.textContent).toContain('65 min')
    expect(within(list).queryByText('00:40')).toBeNull()
  })

  it('finds multiple lines, encodes query values, labels both times and derived results with Lisbon next-day dates', async () => {
    const mock = server()
    await choose()
    const list = await screen.findByRole('list', { name: 'Viagens diretas' })
    expect(list.children).toHaveLength(2)
    const firstTrip = within(list.children[0] as HTMLElement)
    const routeToggle = firstTrip.getByText('Ver percurso')
    fireEvent.click(routeToggle)
    expect(routeToggle.closest('details')?.open).toBe(true)
    const route = firstTrip.getByRole('list', { name: 'Paragens da viagem' })
    expect(within(route).getAllByRole('listitem').map((stop) => stop.textContent)).toEqual(['Origem', 'Destino'])
    expect(within(list).getAllByText('Saída na origem')).toHaveLength(2)
    expect(within(list).getAllByText('Hora prevista no destino')).toHaveLength(2)
    expect(firstTrip.getByText('23:30').getAttribute('datetime')).toBe('2026-07-01T22:30:00Z')
    expect(list.textContent).toContain('02/07/2026')
    expect(firstTrip.getByText('00:40').getAttribute('datetime')).toBe('2026-07-01T23:40:00Z')
    expect(list.textContent).toContain('70 min')
    expect(list.textContent).toContain('Horário derivado para demonstração')
    const queries = mock.mock.calls.filter(([path]) => path.startsWith('/api/v1/trips?')).map(([path]) => new URL(path, 'http://localhost').searchParams)
    expect(queries.map((query) => query.get('line'))).toEqual(['A & 1', 'B'])
    expect(queries.every((query) => query.get('date') === '2026-07-01' && !query.has('stop'))).toBe(true)
  })

  it.each([['Origem', 'Origem'], ['Unknown', 'Destino']])('rejects invalid inputs: %s / %s', async (origin, destination) => {
    const mock = server()
    await choose(origin, destination)
    expect(screen.getByRole('alert')).toBeTruthy()
    expect(mock.mock.calls.some(([path]) => path.startsWith('/api/v1/trips?'))).toBe(false)
  })

  it.each(['origin', 'destination'])('explains ambiguous %s names without requesting trips and recovers', async (field) => {
    const original = field === 'origin' ? stops[0] : stops[1]
    const duplicate = { ...original, id: 'duplicate', name: `  ${original.name.toUpperCase()}  ` }
    const mock = server(undefined, [...stops, duplicate])
    await choose()
    expect(screen.getByRole('alert').textContent).toContain('Há várias paragens com esse nome')
    expect(screen.getByRole('alert').textContent).toContain('Escolhe outra paragem')
    expect(mock.mock.calls.some(([path]) => path.startsWith('/api/v1/trips?'))).toBe(false)
    fireEvent.change(screen.getByLabelText(field === 'origin' ? 'Paragem de origem' : 'Paragem de destino'), { target: { value: 'Isolada' } })
    fireEvent.click(screen.getByRole('button', { name: 'Ver viagens' }))
    expect(await screen.findByText('Não há viagens diretas entre estas paragens na data selecionada.')).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('reports no direct connection without querying unrelated lines', async () => {
    const mock = server()
    await choose('Origem', 'Isolada')
    expect(await screen.findByText('Não há viagens diretas entre estas paragens na data selecionada.')).toBeTruthy()
    expect(mock.mock.calls.some(([path]) => path.startsWith('/api/v1/trips?'))).toBe(false)
  })

  it.each(['no_service', 'no_timetable'])('distinguishes %s from request failure', async (availability) => {
    server((url) => reply({ ...answer(url.searchParams.get('line')!), availability, trips: [] }))
    await choose()
    await screen.findByText(availability === 'no_service' ? 'Não há viagens diretas entre estas paragens na data selecionada.'
      : 'Não foram encontradas viagens diretas nos horários disponíveis. Há linhas sem horário aplicável.')
    expect(screen.queryByRole('alert')).toBeNull()
    if (availability === 'no_timetable') expect(screen.getByText(/Sem horário aplicável à data para/)).toBeTruthy()
  })

  it('keeps valid trips and names the line without a timetable', async () => {
    server((url) => {
      const line = url.searchParams.get('line')!
      return reply(line === 'B'
        ? { ...answer(line), availability: 'no_timetable', timetable: null, trips: [] }
        : answer(line))
    })
    await choose()
    const list = await screen.findByRole('list', { name: 'Viagens diretas' })
    expect(list.children).toHaveLength(1)
    expect(within(list).getByRole('heading', { name: /Linha A/ })).toBeTruthy()
    expect(screen.getByText('Sem horário aplicável à data para: B.')).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it.each(['null', 'omitted'])('uses provisional time for %s arrival keys on the wire', async (kind) => {
    server((url) => {
      const data = answer(url.searchParams.get('line')!)
      if (kind === 'null') {
        Object.assign(data.trips[0].stop_times[1], { arrival_at: null, arrival_local: null })
      }
      return reply(data)
    })
    await choose()
    const list = await screen.findByRole('list', { name: 'Viagens diretas' })
    expect(within(list).getAllByText('Hora prevista no destino')).toHaveLength(2)
    expect(within(list).getAllByText('00:40')).toHaveLength(2)
    expect(within(list).getAllByText('70 min')).toHaveLength(2)
  })

  it.each(['http', 'network'])('withholds partial results on %s failure and retries all candidates', async (failure) => {
    let failed = true
    const mock = server(async (url) => {
      const line = url.searchParams.get('line')!
      if (failed && line === 'B') {
        if (failure === 'network') throw new TypeError('Network unavailable')
        return reply({}, 503)
      }
      return reply(answer(line))
    })
    const queries = () => mock.mock.calls
      .filter(([path]) => path.startsWith('/api/v1/trips?'))
      .map(([path]) => new URL(path, 'http://localhost').searchParams)
    await choose()
    await screen.findByRole('alert')
    expect(screen.queryByRole('list', { name: 'Viagens diretas' })).toBeNull()
    expect(queries()).toHaveLength(2)
    failed = false
    fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' }))
    const list = await screen.findByRole('list', { name: 'Viagens diretas' })
    expect(list.children).toHaveLength(2)
    expect(screen.getByRole('heading', { name: 'Origem → Destino' })).toBeTruthy()
    expect(queries().map((query) => [query.get('line'), query.get('date')])).toEqual([
      ['A & 1', '2026-07-01'], ['B', '2026-07-01'],
      ['A & 1', '2026-07-01'], ['B', '2026-07-01'],
    ])
  })

  it.each([200, 503])('ignores obsolete success/error (%s) after inputs change and a new search completes', async (status) => {
    const old: { resolve: (response: Response) => void; signal: AbortSignal }[] = []
    server((url, signal) => url.searchParams.get('date') === '2026-07-01'
      ? new Promise((resolve) => old.push({ resolve, signal })) : reply(answer(url.searchParams.get('line')!)))
    await choose()
    expect(screen.getByText('A pesquisar viagens diretas…')).toBeTruthy()
    fireEvent.change(screen.getByLabelText('Data da viagem'), { target: { value: '2026-07-02' } })
    expect(old.every((item) => item.signal.aborted)).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'Ver viagens' }))
    await screen.findByRole('list', { name: 'Viagens diretas' })
    await act(async () => old.forEach(({ resolve }) => resolve(reply({}, status))))
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByText(/Data de serviço: 2026-07-02/)).toBeTruthy()
  })

  it('bounds stalled searches and permits retry', async () => {
    let stalled: AbortSignal | undefined
    server((url, signal) => {
      const line = url.searchParams.get('line')!
      if (line !== 'B') return reply(answer(line))
      stalled = signal
      return new Promise<Response>((_resolve, reject) => {
        signal.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')))
      })
    })
    await choose()
    vi.useFakeTimers()
    // The timeout was registered before fake timers; remount the query under fake timers.
    fireEvent.click(screen.getByRole('button', { name: 'Ver viagens' }))
    await act(async () => { await vi.advanceTimersByTimeAsync(9999) })
    expect(stalled?.aborted).toBe(false)
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.queryByRole('list', { name: 'Viagens diretas' })).toBeNull()
    await act(async () => { await vi.advanceTimersByTimeAsync(1) })
    expect(stalled?.aborted).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('demorou demasiado')
    server()
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' })))
    expect(screen.getByRole('list', { name: 'Viagens diretas' })).toBeTruthy()
  })
})
