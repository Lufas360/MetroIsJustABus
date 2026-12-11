// @vitest-environment jsdom
import { act, cleanup, fireEvent, render as renderView, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import NetworkPage from './NetworkPage'
import { MemoryRouter } from 'react-router-dom'
import type { ReactElement } from 'react'

const render = (ui: ReactElement) => renderView(<MemoryRouter>{ui}</MemoryRouter>)

const lines = [
  { id: 'A', code: 'A', name: 'Linha A', color: '#0080FF' },
  { id: 'B', code: 'B', name: 'Linha B', color: '#FF0000' },
]
const variant = (id: string, names: string[]) => ({ id, direction: 'outbound',
  origin_stop_id: names[0], destination_stop_id: names.at(-1), shape: [],
  stops: names.map((name, index) => ({ position: index + 1, stop_id: name, name, lat: 40, lon: -8 })),
})
const detail = (index: number, variants = [variant('ida', ['Inicio', 'Fim'])]) => ({ ...lines[index], variants })
const response = (data: unknown, status = 200) => new Response(JSON.stringify(data), { status })
function server(handle: (path: string, signal: AbortSignal) => Response | Promise<Response>) {
  const mock = vi.fn((path: string, init: RequestInit) => {
    if (path.endsWith('/sources')) return Promise.resolve(response({ snapshot_date: '2026-11-09', attributions: ['AGIT', 'OpenStreetMap'] }))
    return Promise.resolve(handle(path, init.signal as AbortSignal))
  })
  vi.stubGlobal('fetch', mock)
  return mock
}
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.useRealTimers() })

describe('public network browsing (FR-01, FR-01.3)', () => {
  it('shows API colors, variant selection, ordered stops and attributions', async () => {
    const reverse = variant('volta', ['Fim', 'Inicio'])
    reverse.direction = 'inbound'
    const outbound = variant('ida', ['Inicio', 'Fim'])
    outbound.stops.reverse() // UI must use position, not incidental array order.
    server((path) => response(path.endsWith('/lines') ? lines : detail(0, [outbound, reverse])))
    render(<NetworkPage />)
    const button = await screen.findByRole('button', { name: /Linha A/ })
    expect(button.querySelector<HTMLElement>('.line-code')?.style.getPropertyValue('--line-color')).toBe(lines[0].color)
    fireEvent.click(button)
    const select = await screen.findByLabelText('Percurso e sentido')
    const panel = screen.getByRole('region', { name: 'Detalhe da linha' })
    expect(within(panel).getAllByRole('listitem').map((item) => item.textContent)).toEqual(['Inicio', 'Fim'])
    fireEvent.change(select, { target: { value: 'volta' } })
    expect(within(panel).getAllByRole('listitem').map((item) => item.textContent)).toEqual(['Fim', 'Inicio'])
    expect(await screen.findByText('AGIT')).toBeTruthy()
    fireEvent.click(within(panel).getByRole('button', { name: 'Fechar' }))
    expect(screen.queryByRole('region', { name: 'Detalhe da linha' })).toBeNull()
    expect(document.activeElement).toBe(button)
  })

  it.each(['success', 'failure'])('ignores obsolete A %s after B is selected', async (outcome) => {
    let finish!: (value: Response) => void
    let obsoleteSignal: AbortSignal | undefined
    const pending = new Promise<Response>((resolve) => { finish = resolve })
    server((path, signal) => {
      if (path.endsWith('/lines')) return response(lines)
      if (!path.endsWith('/A')) return response(detail(1))
      obsoleteSignal = signal
      return pending
    })
    render(<NetworkPage />)
    fireEvent.click(await screen.findByRole('button', { name: /Linha A/ }))
    expect(screen.getByText('A carregar paragens…')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'B — Linha B' }))
    await screen.findByRole('heading', { name: 'Inicio → Fim' })
    expect(obsoleteSignal?.aborted).toBe(true)
    await act(async () => finish(outcome === 'success' ? response(detail(0)) : response({}, 503)))
    expect(screen.getByRole('button', { name: 'B — Linha B' }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('shows 503 as an error, retries, and distinguishes empty lines', async () => {
    let failed = true
    server(() => failed ? response({}, 503) : response([]))
    render(<NetworkPage />)
    await screen.findByRole('alert')
    expect(screen.queryByText('Não há linhas disponíveis.')).toBeNull()
    failed = false
    fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' }))
    expect(await screen.findByText('Não há linhas disponíveis.')).toBeTruthy()
  })

  it.each([404, 503])('handles detail status %s and retries', async (status) => {
    let failed = true
    server((path) => response(path.endsWith('/lines') ? lines : failed ? {} : detail(0), path.endsWith('/lines') || !failed ? 200 : status))
    render(<NetworkPage />)
    fireEvent.click(await screen.findByRole('button', { name: /Linha A/ }))
    const alert = await screen.findByRole('alert')
    if (status === 404) expect(alert.textContent).toContain('não foi encontrada')
    failed = false
    fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' }))
    expect(await screen.findByLabelText('Percurso e sentido')).toBeTruthy()
  })

  it.each([{ variants: [] }, { variants: [variant('empty', [])] }])('distinguishes empty variants/stops: $variants', async ({ variants }) => {
    server((path) => response(path.endsWith('/lines') ? lines : detail(0, variants)))
    render(<NetworkPage />)
    fireEvent.click(await screen.findByRole('button', { name: /Linha A/ }))
    expect(await screen.findByText(variants.length ? 'Este percurso não tem paragens disponíveis.' : 'Esta linha não tem percursos disponíveis.')).toBeTruthy()
  })

  it('aborts in-flight requests on unmount', async () => {
    const signals: AbortSignal[] = []
    vi.stubGlobal('fetch', vi.fn((_path: string, init: RequestInit) => {
      signals.push(init.signal as AbortSignal)
      return new Promise(() => {})
    }))
    const view = render(<NetworkPage />)
    await waitFor(() => expect(signals.length).toBe(2))
    view.unmount()
    expect(signals.every((signal) => signal.aborted)).toBe(true)
  })

  it('recovers credits independently after one transient failure', async () => {
    let sourceCalls = 0
    const fetch = vi.fn((request: string) => Promise.resolve(
      request.endsWith('/sources')
        ? (++sourceCalls === 1 ? response({}, 503) : response({ attributions: ['AGIT'] }))
        : response(request.endsWith('/lines') ? lines : detail(0)),
    ))
    vi.stubGlobal('fetch', fetch)
    render(<NetworkPage />)
    fireEvent.click(await screen.findByRole('button', { name: /Linha A/ }))
    await screen.findByLabelText('Percurso e sentido')
    expect(await screen.findByText('AGIT')).toBeTruthy()
    expect(sourceCalls).toBe(2)
    expect(fetch.mock.calls.filter(([url]) => url.endsWith('/lines'))).toHaveLength(1)
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('bounds credit recovery and aborts its pending retry on unmount', async () => {
    const sourceSignals: AbortSignal[] = []
    const fetch = vi.fn((request: string, init: RequestInit) => {
      if (!request.endsWith('/sources')) return Promise.resolve(response(lines))
      sourceSignals.push(init.signal as AbortSignal)
      return sourceSignals.length === 1 ? Promise.resolve(response({}, 503)) : new Promise<Response>(() => {})
    })
    vi.stubGlobal('fetch', fetch)
    const page = render(<NetworkPage />)
    await waitFor(() => expect(sourceSignals).toHaveLength(2))
    page.unmount()
    expect(sourceSignals[1].aborted).toBe(true)
  })

  it('stops retrying credits after a persistent error', async () => {
    const fetch = vi.fn((request: string) => Promise.resolve(
      request.endsWith('/sources') ? response({}, 503) : response(lines),
    ))
    vi.stubGlobal('fetch', fetch)
    await act(async () => { render(<NetworkPage />) })
    expect(fetch.mock.calls.filter(([url]) => url.endsWith('/sources'))).toHaveLength(2)
    expect(screen.getByRole('button', { name: /Linha A/ })).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('bounds a hung request and allows recovery', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('fetch', vi.fn((_path: string, init: RequestInit) => new Promise((_resolve, reject) => {
      init.signal?.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')))
    })))
    render(<NetworkPage />)
    await act(async () => { await vi.advanceTimersByTimeAsync(9999) })
    expect(screen.queryByRole('alert')).toBeNull()
    await act(async () => { await vi.advanceTimersByTimeAsync(1) })
    expect(screen.getAllByRole('alert')[0].textContent).toContain('demorou demasiado')
    server(() => response(lines))
    await act(async () => { fireEvent.click(screen.getAllByRole('button', { name: 'Tentar novamente' })[0]) })
    expect(screen.getByRole('button', { name: /Linha A/ })).toBeTruthy()
  })
})
