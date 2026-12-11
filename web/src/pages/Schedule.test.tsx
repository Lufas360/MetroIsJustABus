// @vitest-environment jsdom
import { act, cleanup, fireEvent, render as renderView, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import NetworkPage from './NetworkPage'
import { MemoryRouter } from 'react-router-dom'
import type { ReactElement } from 'react'
import type { ScheduledTrip } from '../api/types'

const render = (ui: ReactElement) => renderView(<MemoryRouter>{ui}</MemoryRouter>)

const stop = { position: 1, stop_id: 'stop & 1', name: 'Estação', lat: 40, lon: -8 }
const line = { id: 'S1', code: 'S1', name: 'Suburbano', color: '#008000' }
const variant = { id: 'out', direction: 'outbound', origin_stop_id: stop.stop_id, destination_stop_id: stop.stop_id, stops: [stop], shape: [] }
const trip = (id: string, at: string, kind: ScheduledTrip['timetable_kind'] = 'official', variantId = 'out', lineId = 'S1'): ScheduledTrip => ({
  planned_trip_id: id, dated_trip_id: `${id}@2026-07-01`, line_id: lineId, variant_id: variantId,
  direction: 'outbound', timetable_kind: kind,
  stop_times: [{ ...stop, expected_at: at, expected_local: at }],
})
const answer = (trips: ReturnType<typeof trip>[] = []) => ({
  service_date: '2026-07-01', day_type: 'working_day', availability: 'service',
  timetable: { kind: 'official', valid_from: '2026-01-01' }, trips,
})
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })
function server(handle: (url: URL, signal: AbortSignal) => Response | Promise<Response>, stops = variant.stops) {
  const mock = vi.fn((path: string, init: RequestInit) => {
    const url = new URL(path, 'http://localhost')
    if (url.pathname === '/api/v1/lines') return Promise.resolve(response([line]))
    if (url.pathname === '/api/v1/lines/S1') return Promise.resolve(response({ ...line, variants: [{ ...variant, stops }, { ...variant, id: 'back' }] }))
    if (url.pathname.endsWith('/sources')) return Promise.resolve(response({ snapshot_date: '2026-07-01', attributions: ['AGIT'] }))
    return Promise.resolve(handle(url, init.signal as AbortSignal))
  })
  vi.stubGlobal('fetch', mock)
  return mock
}
async function selectStop() {
  render(<NetworkPage />)
  fireEvent.click(await screen.findByRole('button', { name: 'S1 — Suburbano' }))
  const input = await screen.findByLabelText('Data de serviço')
  fireEvent.change(input, { target: { value: '2026-07-01' } })
  fireEvent.click(screen.getAllByRole('button', { name: stop.name })[0])
}
async function passages() {
  const summary = await screen.findByText('Ver chegadas e detalhes das passagens')
  if (!(summary.parentElement as HTMLDetailsElement).open) fireEvent.click(summary)
  return screen.findByRole('list', { name: 'Passagens previstas' })
}

afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

describe('stop schedules (FR-01, FR-01.4, NET-012, NFR-11)', () => {
  it('uses the full trip to find a diversion at a different stop and excludes cancelled departures', async () => {
    const start = '2026-07-01T22:30:00Z'
    const later = '2026-07-01T23:40:00Z'
    const destination = { ...stop, stop_id: 'destination', position: 2 }
    const cancelled = trip('cancelled', start)
    const diverted = trip('diverted', start)
    vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-07-01T22:00:00Z'))
    server(url => {
      if (url.pathname.endsWith('/disruptions')) return response({
        next_cursor: null, automatic_may_be_out_of_date: false,
        items: [
          { id: 'a', kind: 'cancellation', dated_trip_id: cancelled.dated_trip_id,
            description: 'Supressão confirmada', scopes: [{ kind: 'trip', id: 'cancelled' }], starts_at: start, ends_at: null },
          { id: 'b', kind: 'diversion', dated_trip_id: null, description: 'Percurso alternativo',
            scopes: [{ kind: 'stop', id: 'destination' }], starts_at: later, ends_at: null },
        ],
      })
      if (url.searchParams.has('stop')) return response(answer([cancelled, diverted]))
      return response(answer([cancelled, { ...diverted, stop_times: [...diverted.stop_times,
        { ...destination, expected_at: later, expected_local: later }] }]))
    }, [stop, destination])
    await selectStop()
    const heading = await screen.findByRole('heading', { name: /partidas/i })
    const departures = within(heading.parentElement!)
    expect(await departures.findByText(/Percurso alternativo/)).toBeTruthy()
    expect(heading.parentElement!.querySelectorAll('time')).toHaveLength(1)
    expect(await within(await passages()).findByText(/Supressão confirmada/)).toBeTruthy()
  })


  it('keeps scheduled stop calls when the disruption request times out', async () => {
    const timeout = new AbortController()
    const originalTimeout = AbortSignal.timeout.bind(AbortSignal)
    vi.spyOn(AbortSignal, 'timeout').mockImplementation(ms =>
      ms === 10_000 ? timeout.signal : originalTimeout(ms))
    const expected = '2026-07-01T22:30:00Z'
    server((url, signal) => {
      if (url.pathname.endsWith('/disruptions')) return new Promise((_, reject) => {
        signal.addEventListener('abort', () => reject(signal.reason), { once: true })
      })
      return response(answer([trip('available', expected)]))
    })
    await selectStop()
    const scheduled = await passages()
    expect(scheduled.querySelector('time')?.dateTime).toBe(expected)
    await act(async () => { timeout.abort(new DOMException('Timed out', 'TimeoutError')) })
    expect(await screen.findByText(/avisos de serviço podem estar desatualizados/)).toBeTruthy()
    expect(scheduled.querySelector('time')?.dateTime).toBe(expected)
  })

  it('excludes the terminal occurrence from next departures and keeps its arrival details', async () => {
    const earlier = '2026-07-01T06:05:00Z'
    const final = '2026-07-01T06:25:00Z'
    const arrival = '2026-07-01T06:24:30Z'
    const terminal = { ...stop, position: 3 }
    vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-07-01T05:00:00Z'))
    server(() => response(answer([
      trip('earlier', earlier),
      { ...trip('terminal', final), stop_times: [{ ...terminal, expected_at: final, expected_local: final, arrival_at: arrival }] },
    ])), [stop, { ...stop, stop_id: 'between', position: 2 }, terminal])
    await selectStop()
    const heading = await screen.findByRole('heading', { name: /partidas/i })
    expect(Array.from(heading.parentElement!.querySelectorAll('time')).map(time => time.dateTime)).toEqual([earlier])
    expect(Array.from((await passages()).querySelectorAll('time')).map(time => time.dateTime)).toContain(arrival)
  })

  it('groups departures by local date and hour, keeping minutes and seconds exact', async () => {
    server(() => response(answer([
      trip('first', '2026-07-01T06:05:00Z'),
      trip('second', '2026-07-01T06:25:15Z'),
      trip('night', '2026-07-01T23:10:00Z'),
    ])))
    await selectStop()
    const board = await screen.findByRole('table', { name: 'Horário de saídas' })
    expect(within(board).getAllByRole('row')).toHaveLength(3)
    expect(board.textContent).toContain('01/07/2026')
    expect(board.textContent).toContain('02/07/2026')
    expect(within(board).getByText('05')).toBeTruthy()
    expect(within(board).getByText('25:15')).toBeTruthy()
    expect(Array.from(board.querySelectorAll('time')).map((t) => t.dateTime)).toEqual([
      '2026-07-01T06:05:00Z', '2026-07-01T06:25:15Z', '2026-07-01T23:10:00Z',
    ])
    expect((screen.getByText('Ver chegadas e detalhes das passagens').parentElement as HTMLDetailsElement).open).toBe(false)
    expect((await passages()).textContent).toContain('Saída:')
  })

  it.each([undefined, null, '2026-07-01T12:00:00Z'])('distinguishes missing arrival from departure (%s)', async (arrival_at) => {
    const data = trip('dwell', '2026-07-01T12:02:00Z')
    if (arrival_at !== undefined) {
      Object.assign(data.stop_times[0], { arrival_at, arrival_local: arrival_at && '2026-07-01T13:00:00+01:00' })
    }
    server(() => response(answer([data])))
    await selectStop()
    const list = await passages()
    expect(list.textContent).toContain(arrival_at ? '13:00:00' : 'não disponível')
    expect(list.textContent).toContain('Saída: 01/07/2026, 13:02:00')
  })

  it.each(['official', 'derived'] as const)('shows API day type and %s timetable metadata', async (kind) => {
    server(() => response({
      ...answer([trip('metadata', '2026-07-01T12:02:00Z', kind)]),
      day_type: 'saturday',
      timetable: { kind, valid_from: '2026-01-01' },
    }))
    await selectStop()
    expect(await screen.findByText(/Sábado/)).toBeTruthy()
    const label = kind === 'official' ? 'Horário oficial' : 'Horário derivado para demonstração'
    expect(screen.getByText(`${label} · Válido desde 2026-01-01`)).toBeTruthy()
  })

  it('encodes the stop, filters the current line/variant, labels derived trips and shows Lisbon next-day times', async () => {
    const mock = server(() => response(answer([
      trip('night', '2026-07-01T23:30:15Z', 'derived'),
      trip('other-direction', '2026-07-01T12:00:00Z', 'official', 'back'),
      trip('other-line', '2026-07-01T12:00:00Z', 'official', 'out', 'S2'),
    ])))
    await selectStop()
    const list = await passages()
    expect(within(list).getAllByRole('listitem')).toHaveLength(1)
    expect(list.textContent).toContain('02/07/2026')
    expect(list.textContent).toContain('00:30:15')
    expect(list.textContent).toContain('Derivado para demonstração')
    const path = mock.mock.calls.find(([url]) => url.startsWith('/api/v1/trips'))![0]
    const query = new URL(path, 'http://localhost').searchParams
    expect(query.get('stop')).toBe('stop & 1')
    expect(query.get('date')).toBe('2026-07-01')
    expect(query.has('line')).toBe(false)
  })

  it.each(['no_service', 'no_timetable', 'other_variant'])('distinguishes %s from request errors', async (state) => {
    server(() => response({ ...answer(state === 'other_variant' ? [trip('back', '2026-07-01T12:00:00Z', 'official', 'back')] : []),
      availability: state === 'other_variant' ? 'service' : state,
      timetable: state === 'no_timetable' ? null : { kind: 'derived', valid_from: '2026-01-01' },
    }))
    await selectStop()
    await screen.findByText(state === 'no_timetable' ? 'Não existe horário aplicável à data selecionada.' : 'Não há viagens neste percurso e paragem para a data selecionada.')
    expect(screen.queryByRole('alert')).toBeNull()
    if (state !== 'no_timetable') expect(screen.getByText(/Horário derivado para demonstração/)).toBeTruthy()
  })

  it.each([404, 503])('recovers from %s without losing the line or date', async (status) => {
    let failed = true
    server(() => failed ? response({}, status) : response(answer([trip('winter', '2026-11-13T08:00:00Z')])))
    await selectStop()
    const error = await screen.findByRole('alert')
    if (status === 404) expect(error.textContent).toContain('paragem')
    expect(screen.queryByText(/Não há viagens/)).toBeNull()
    failed = false
    fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' }))
    expect((await passages()).textContent).toContain('08:00:00')
    expect((screen.getByLabelText('Data de serviço') as HTMLInputElement).value).toBe('2026-07-01')
    expect(screen.getByRole('heading', { name: 'Estação → Estação' })).toBeTruthy()
  })

  it.each([200, 503])('ignores an obsolete date response (%s) even when transport ignores abort', async (status) => {
    let finish!: (value: Response) => void
    let firstSignal: AbortSignal | undefined
    server((url, signal) => {
      if (url.searchParams.get('date') === '2026-07-01') {
        firstSignal = signal
        return new Promise((resolve) => { finish = resolve })
      }
      return response({ ...answer([trip('new', '2026-07-02T08:00:00Z')]), service_date: '2026-07-02' })
    })
    await selectStop()
    fireEvent.change(screen.getByLabelText('Data de serviço'), { target: { value: '2026-07-02' } })
    await passages()
    expect(firstSignal?.aborted).toBe(true)
    await act(async () => finish(response(answer([trip('old', '2026-07-01T01:00:00Z')]), status)))
    expect(screen.getByText(/Data de serviço: 2026-07-02/)).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.queryByText(/02:00:00/)).toBeNull()
  })

  it('clears schedule selection on variant change and avoids requests for an empty date', async () => {
    const mock = server(() => response(answer([])))
    await selectStop()
    await screen.findByText(/Não há viagens/)
    const count = mock.mock.calls.length
    fireEvent.change(screen.getByLabelText('Data de serviço'), { target: { value: '' } })
    expect(screen.getByRole('alert').textContent).toContain('data de serviço válida')
    expect(screen.queryByText(/Não há viagens/)).toBeNull()
    expect(mock.mock.calls).toHaveLength(count)
    fireEvent.change(screen.getByLabelText('Percurso e sentido'), { target: { value: 'back' } })
    expect(screen.getByRole('button', { name: stop.name }).getAttribute('aria-expanded')).toBe('false')
    expect(screen.queryByRole('list', { name: 'Passagens previstas' })).toBeNull()
    expect(screen.queryByRole('alert')).toBeNull()
  })
})
it('shows only the first three future departures for the selected direction', async () => {
  const clock = vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-07-01T10:00:00Z'))
  try {
    server(() => response(answer(['11:00', '09:59', '10:01', '10:50', '10:30'].map(time =>
      trip(time, '2026-07-01T' + time + ':00Z')))), [{ ...stop }, { ...stop, position: 2, stop_id: 'terminal', name: 'Terminal' }])
    await selectStop()
    const heading = await screen.findByText('Próximas partidas · Estação')
    const times = heading.parentElement!.querySelectorAll('time')
    expect(Array.from(times, time => time.dateTime)).toEqual(['10:01', '10:30', '10:50'].map(time => '2026-07-01T' + time + ':00Z'))
  } finally { clock.mockRestore() }
})
