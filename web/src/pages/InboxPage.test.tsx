// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { AuthContext, type AuthContextValue } from '../auth/context'
import App from '../App'
import InboxPage from './InboxPage'
import InboxProvider from '../api/InboxProvider'

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  sessionStorage.clear()
  vi.unstubAllGlobals()
})

const notification = {
  id: 'notice-1', title: 'Circulação interrompida', body: 'Alteração na linha U1.',
  created_at: '2026-12-08T10:00:00Z', read_at: null,
}
const passenger: AuthContextValue = {
  state: { status: 'authenticated', token: 'fixture', user: { id: 'passenger', role: 'passenger', email: 'fixture@example.test' } },
  busy: false, error: null, blockedUntil: 0,
  login: vi.fn(), logout: vi.fn(), retry: vi.fn(), clearError: vi.fn(),
}

it('loads persisted items, deduplicates replay and supports saved subscriptions', async () => {
  const sub = { id: 'subscription-1', target_kind: 'line', target_id: 'U1' }
  const fetcher = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/lines')) return Response.json([{ id: 'U1', name: 'U1' }])
    if (url.endsWith('/stream')) return new Response(new ReadableStream({
      start(controller) { controller.enqueue(new TextEncoder().encode(': ready\n\nevent: notification\ndata: {}\n\n')) },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/read')) return Response.json({ ...notification, read_at: '2026-12-08T10:01:00Z' })
    if (url.endsWith('/subscriptions')) return Response.json(init?.method === 'POST' ? sub : [])
    if (init?.method === 'DELETE') return new Response(null, { status: 204 })
    if (url.endsWith('since=two')) return Response.json({ items: [], next_since: null })
    return Response.json({ items: [notification], next_since: url.endsWith('since=one') ? 'two' : 'one' })
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox()

  expect(await screen.findAllByText(notification.title)).toHaveLength(1)
  await waitFor(() => expect(fetcher.mock.calls.some(([url]) => url.endsWith('since=two'))).toBe(true))
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Subscrever' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Marcar como lida' }))
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Marcar como lida' })).toBeNull())
  expect(screen.queryByText(notification.title)).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Todas (1)' }))
  expect(screen.getByText(notification.title)).toBeTruthy()
  fireEvent.click(screen.getByRole('link', { name: 'Gerir subscrições' }))
  expect(screen.queryByText(notification.title)).toBeNull()
  expect(screen.getByRole('link', { name: 'Voltar às notificações' }).getAttribute('href')).toBe('/notifications?filter=all')
  await screen.findByText('Ainda não tens subscrições.')
  await screen.findByRole('option', { name: 'U1' })
  fireEvent.change(screen.getByLabelText('Linha'), { target: { value: 'U1' } })
  fireEvent.click(screen.getByRole('button', { name: 'Subscrever' }))
  const cancel = await screen.findByRole('button', { name: 'Cancelar subscrição de Linha U1' })
  fireEvent.click(cancel)
  await screen.findByText('Ainda não tens subscrições.')
})

it('does not request passenger data for a staff session', () => {
  const fetcher = vi.fn()
  vi.stubGlobal('fetch', fetcher)
  const staff: AuthContextValue = {
    ...passenger,
    state: { status: 'authenticated', token: 'staff', user: { id: 'staff', role: 'operator', email: 'staff@example.test' } },
  }
  render(<MemoryRouter><AuthContext.Provider value={staff}><InboxProvider><InboxPage /></InboxProvider></AuthContext.Provider></MemoryRouter>)
  expect(screen.queryByRole('heading', { name: 'Caixa de entrada' })).toBeNull()
  expect(fetcher).not.toHaveBeenCalled()
})

function inboxRoute(context = passenger, path = '/notifications') {
  return <MemoryRouter initialEntries={[path]}><AuthContext.Provider value={context}><InboxProvider><Routes>
    <Route path="/notifications" element={<InboxPage />} />
    <Route path="/notifications/subscriptions" element={<InboxPage subscriptions />} />
  </Routes></InboxProvider></AuthContext.Provider></MemoryRouter>
}

function mountInbox(context = passenger, path = '/notifications') {
  return render(inboxRoute(context, path))
}

it('waits for ready and falls back at 30 seconds if the stream stays silent', async () => {
  vi.useFakeTimers()
  const inbox = vi.fn(() => Response.json({ items: [notification], next_since: 'one' }))
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream(), {
      headers: { 'Content-Type': 'text/event-stream' },
    })
    if (url.includes('since=one')) return Response.json({ items: [], next_since: null })
    if (url.endsWith('/notifications')) return inbox()
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox()
  await act(async () => vi.advanceTimersByTimeAsync(29999))
  expect(inbox).not.toHaveBeenCalled()
  await act(async () => vi.advanceTimersByTimeAsync(1))
  expect(inbox).toHaveBeenCalledOnce()
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  await act(async () => vi.advanceTimersByTimeAsync(5000))
  expect(fetcher.mock.calls.filter(([url]) => url.endsWith('/stream'))).toHaveLength(2)
  expect(inbox).toHaveBeenCalledOnce()
  await act(async () => vi.advanceTimersByTimeAsync(24999))
  expect(fetcher.mock.calls.filter(([url]) => url.endsWith('since=one'))).toHaveLength(1)
  await act(async () => vi.advanceTimersByTimeAsync(1))
  expect(fetcher.mock.calls.filter(([url]) => url.endsWith('since=one'))).toHaveLength(2)
})

it.each(['stream', 'inbox', 'auth_expired'])('aborts and clears a cached inbox after session rejection on %s', async (route) => {
  sessionStorage.setItem('metro.passenger.inbox.v1', JSON.stringify({
    owner: 'passenger', items: [notification], cursor: null,
  }))
  const logout = vi.fn()
  const fetcher = vi.fn<(url: string, init?: RequestInit) => Promise<Response>>(async url => {
    if (url.endsWith('/stream')) return route === 'stream' ? new Response(null, { status: 401 })
      : new Response(route === 'auth_expired' ? ': ready\n\nevent: auth_expired\ndata: {}\n\n' : ': ready\n\n',
        { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/notifications')) return route === 'inbox' ? new Response(null, { status: 401 })
      : Response.json({ items: [], next_since: null })
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox({ ...passenger, logout })
  await waitFor(() => expect(logout).toHaveBeenCalledOnce())
  expect(screen.queryByText(notification.title)).toBeNull()
  expect(sessionStorage.getItem('metro.passenger.inbox.v1')).toBeNull()
  expect(fetcher.mock.calls.find(([url]) => url.endsWith('/stream'))?.[1]?.signal?.aborted).toBe(true)
})

it('retains a subscription until server confirmation and keeps duplicate creates singular', async () => {
  const sub = { id: 'existing', target_kind: 'line', target_id: 'U1' }
  let saved = true
  let completeDelete: (response: Response) => void = () => undefined
  const fetcher = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/lines')) return Response.json([{ id: 'U1', name: 'U1' }])
    if (url.endsWith('/stream')) return new Response(new ReadableStream(), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/subscriptions')) return Response.json(init?.method === 'POST' ? sub : saved ? [sub] : [])
    if (url.endsWith('/subscriptions/existing')) return new Promise<Response>(resolve => {
      completeDelete = response => { if (response.ok) saved = false; resolve(response) }
    })
    return Response.json({ items: [], next_since: null })
  })
  vi.stubGlobal('fetch', fetcher)
  const page = mountInbox(passenger, '/notifications/subscriptions')
  const cancel = { name: 'Cancelar subscrição de Linha U1' }
  await screen.findByRole('button', cancel)
  await screen.findByRole('option', { name: 'U1' })
  for (let count = 0; count < 2; count++) {
    fireEvent.change(screen.getByLabelText('Linha'), { target: { value: 'U1' } })
    fireEvent.click(screen.getByRole('button', { name: 'Subscrever' }))
    await waitFor(() => expect((screen.getByLabelText('Linha') as HTMLSelectElement).value).toBe(''))
  }
  expect(fetcher.mock.calls.filter(([, request]) => request?.method === 'POST')).toHaveLength(2)
  expect(screen.getAllByRole('button', cancel)).toHaveLength(1)
  fireEvent.click(screen.getByRole('button', cancel))
  expect(screen.getByRole('button', cancel)).toBeTruthy()
  await act(async () => completeDelete(new Response(null, { status: 503 })))
  expect(screen.getByRole('alert').textContent).toContain('Tenta novamente')
  expect(screen.queryByRole('dialog')).toBeNull()
  fireEvent.click(screen.getByRole('button', cancel))
  await act(async () => completeDelete(new Response(null, { status: 204 })))
  expect(screen.queryByRole('button', cancel)).toBeNull()
  page.unmount()
  await act(async () => { mountInbox(passenger, '/notifications/subscriptions') })
  expect(screen.queryByRole('button', cancel)).toBeNull()
})

it('bounds a fallback HTTP timeout and resumes the checkpoint when ready returns', async () => {
  vi.useFakeTimers()
  let openStream: ReadableStreamDefaultController<Uint8Array> | undefined
  const pages = vi.fn<(signal?: AbortSignal | null) => Promise<Response>>(() => Promise.resolve(Response.json({ items: [], next_since: null })))
  pages.mockImplementationOnce(signal => new Promise((_resolve, reject) => {
    signal?.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')), { once: true })
  }))
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream<Uint8Array>({
      start(controller) { openStream = controller },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.includes('/notifications?')) return pages(options?.signal)
    return Response.json([])
  })
  sessionStorage.setItem('metro.passenger.inbox.v1', JSON.stringify({
    owner: 'passenger', items: [{ ...notification, read_at: notification.created_at }], cursor: 'saved',
  }))
  vi.stubGlobal('fetch', fetcher)
  mountInbox(passenger, '/notifications?filter=all')
  await act(async () => vi.advanceTimersByTimeAsync(30000))
  expect(pages).toHaveBeenCalledOnce()
  await act(async () => vi.advanceTimersByTimeAsync(9999))
  expect(pages.mock.calls[0][0]?.aborted).toBe(false)
  await act(async () => vi.advanceTimersByTimeAsync(1))
  expect(pages.mock.calls[0][0]?.aborted).toBe(true)
  expect(pages).toHaveBeenCalledOnce()
  await act(async () => openStream?.enqueue(new TextEncoder().encode(': ready\n\n')))
  expect(pages).toHaveBeenCalledTimes(2)
  expect(fetcher.mock.calls.filter(([url]) => url.endsWith('?since=saved'))).toHaveLength(2)
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Marcar como lida' })).toBeNull()
  await act(async () => vi.advanceTimersByTimeAsync(20000))
  expect(pages).toHaveBeenCalledTimes(2)
})

it('honors readiness received while a fallback request is timing out', async () => {
  vi.useFakeTimers()
  let stream: ReadableStreamDefaultController<Uint8Array> | undefined
  const read = vi.fn<(signal?: AbortSignal | null) => Promise<Response>>()
    .mockImplementationOnce(signal => new Promise((_resolve, reject) => {
      signal?.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')), { once: true })
    }))
    .mockResolvedValue(Response.json({ items: [], next_since: null }))
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream<Uint8Array>({
      start(controller) { stream = controller },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/notifications?since=saved')) return read(init?.signal)
    return Response.json([])
  }))
  sessionStorage.setItem('metro.passenger.inbox.v1', JSON.stringify({
    owner: 'passenger', items: [{ ...notification, read_at: notification.created_at }], cursor: 'saved',
  }))
  mountInbox(passenger, '/notifications?filter=all')
  await act(async () => vi.advanceTimersByTimeAsync(35000))
  await act(async () => stream?.enqueue(new TextEncoder().encode(': ready\n\n')))
  expect(read).toHaveBeenCalledOnce()
  await act(async () => vi.advanceTimersByTimeAsync(5000))
  expect(read.mock.calls[0][0]?.aborted).toBe(true)
  expect(read).toHaveBeenCalledTimes(2)
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Marcar como lida' })).toBeNull()
})

it('resets one invalid cursor without discarding confirmed data or looping', async () => {
  sessionStorage.setItem('metro.passenger.inbox.v1', JSON.stringify({
    owner: 'passenger', items: [{ ...notification, read_at: notification.created_at }], cursor: 'old',
  }))
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream({
      start(controller) { controller.enqueue(new TextEncoder().encode(': ready\n\n')) },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.includes('/notifications')) return Response.json({ error: 'invalid_cursor' }, { status: 400 })
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox(passenger, '/notifications?filter=all')
  await screen.findByRole('alert')
  expect(fetcher.mock.calls.map(([url]) => url).filter(url => url.includes('/notifications') && !url.endsWith('/stream')))
    .toEqual(['/api/v1/notifications?since=old', '/api/v1/notifications'])
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Marcar como lida' })).toBeNull()
})

it('discarding an account aborts in-flight reads and excludes their late response', async () => {
  let complete: (response: Response) => void = () => undefined
  sessionStorage.setItem('metro.passenger.inbox.v1', JSON.stringify({
    owner: 'passenger', items: [notification], cursor: null,
  }))
  let oldSignal: AbortSignal | null | undefined
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream({
      start(controller) { controller.enqueue(new TextEncoder().encode(': ready\n\n')) },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (!url.endsWith('/notifications')) return Response.json([])
    if (new Headers(init?.headers).get('Authorization') !== 'Bearer fixture') return Response.json({ items: [], next_since: null })
    oldSignal = init?.signal
    return new Promise<Response>(resolve => { complete = resolve })
  }))
  const page = mountInbox()
  await waitFor(() => expect(oldSignal).toBeDefined())
  const other: AuthContextValue = {
    ...passenger,
    state: { status: 'authenticated', token: 'other', user: { id: 'other', role: 'passenger', email: 'other@example.test' } },
  }
  page.rerender(inboxRoute(other))
  expect(screen.queryByText(notification.title)).toBeNull()
  expect(oldSignal?.aborted).toBe(true)
  expect(sessionStorage.getItem('metro.passenger.inbox.v1')).toBeNull()
  await act(async () => complete(Response.json({ items: [notification], next_since: 'old' })))
  expect(screen.queryByText(notification.title)).toBeNull()
  expect(sessionStorage.getItem('metro.passenger.inbox.v1') ?? '').not.toContain(notification.title)
})

it('ignores a stale catalog and clears a trip after its date or line changes', async () => {
  let finishStop: (response: Response) => void = () => undefined
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/lines')) return Response.json([{ id: 'U1', name: 'U1' }, { id: 'U2', name: 'U2' }])
    if (url.endsWith('/stops')) return new Promise<Response>(resolve => { finishStop = resolve })
    if (url.includes('/trips?')) return Response.json({ trips: [{
      dated_trip_id: 'trip@date', stop_times: [{ name: 'Partida', expected_at: notification.created_at }],
    }] })
    if (url.endsWith('/stream')) return new Response(new ReadableStream(), { headers: { 'Content-Type': 'text/event-stream' } })
    return Response.json([])
  }))
  mountInbox(passenger, '/notifications/subscriptions')
  await screen.findByRole('option', { name: 'U1' })
  fireEvent.change(screen.getByLabelText('Tipo'), { target: { value: 'stop' } })
  fireEvent.change(screen.getByLabelText('Tipo'), { target: { value: 'trip' } })
  fireEvent.change(screen.getByLabelText('Linha da viagem'), { target: { value: 'U1' } })
  await screen.findByRole('option', { name: /Partida/ })
  await act(async () => finishStop(Response.json([{ id: 'old', name: 'Paragem antiga' }])))
  expect(screen.queryByRole('option', { name: 'Paragem antiga' })).toBeNull()
  const trip = screen.getByLabelText('Viagem') as HTMLSelectElement
  fireEvent.change(trip, { target: { value: 'trip@date' } })
  fireEvent.change(screen.getByLabelText('Data de serviço'), { target: { value: '2027-01-03' } })
  expect(trip.value).toBe('')
  await screen.findByRole('option', { name: /Partida/ })
  fireEvent.change(trip, { target: { value: 'trip@date' } })
  fireEvent.change(screen.getByLabelText('Linha da viagem'), { target: { value: 'U2' } })
  expect(trip.value).toBe('')
})

it('merges live data without jumping the checkpoint and recovers a trailing dropped frame', async () => {
  vi.useFakeTimers()
  let emit: (frame: string) => void = () => undefined
  const dropped = { ...notification, id: 'later', title: 'Aviso recuperado' }
  let startupCommitted = false
  let droppedPersisted = false
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream<Uint8Array>({
      start(controller) { emit = frame => controller.enqueue(new TextEncoder().encode(frame)) },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/subscriptions')) return Response.json([{ id: 'existing', target_kind: 'line', target_id: 'U1' }])
    if (url.endsWith('/notifications')) return startupCommitted
      ? Response.json({ items: [notification], next_since: 'first' })
      : Response.json({ items: [], next_since: null })
    if (url.endsWith('since=first') && droppedPersisted) return Response.json({ items: [dropped], next_since: 'last' })
    if (url.includes('/notifications?')) return Response.json({ items: [], next_since: null })
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox()
  await act(async () => vi.advanceTimersByTimeAsync(0))
  expect(screen.queryByText(notification.title)).toBeNull()
  expect(fetcher.mock.calls.some(([url]) => url.endsWith('/subscriptions'))).toBe(false)
  expect(fetcher.mock.calls.some(([url]) => url.endsWith('/notifications'))).toBe(false)
  startupCommitted = true
  await act(async () => emit(': ready\n\nevent: notification\nid: live-cursor\ndata: ' + JSON.stringify(notification) + '\n\n'))
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  expect(fetcher.mock.calls.some(([url]) => url.includes('live-cursor'))).toBe(false)
  droppedPersisted = true
  await act(async () => vi.advanceTimersByTimeAsync(30000))
  expect(screen.getAllByText(dropped.title)).toHaveLength(1)
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
})

it('starts fallback immediately on early closure and reconnects once after five seconds', async () => {
  vi.useFakeTimers()
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return new Response('', { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/notifications')) return Response.json({ items: [], next_since: null })
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox()
  const calls = (suffix: string) => fetcher.mock.calls.filter(([url]) => url.endsWith(suffix)).length
  await act(async () => vi.advanceTimersByTimeAsync(4999))
  expect(calls('/stream')).toBe(1)
  expect(calls('/notifications')).toBe(1)
  await act(async () => vi.advanceTimersByTimeAsync(1))
  expect(calls('/stream')).toBe(2)
  expect(calls('/notifications')).toBe(1)
})

it('skips a fallback tick while the previous pass is still paging', async () => {
  vi.useFakeTimers()
  let page = 0
  const read = vi.fn(async () => {
    const index = ++page
    await new Promise(resolve => setTimeout(resolve, 8000))
    return index <= 3 ? Response.json({ items: [notification], next_since: String(index) })
      : Response.json({ items: [], next_since: null })
  })
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream(), {
      headers: { 'Content-Type': 'text/event-stream' },
    })
    if (url.includes('/notifications')) return read()
    return Response.json([])
  }))
  mountInbox()
  await act(async () => vi.advanceTimersByTimeAsync(60000))
  expect(read).toHaveBeenCalledTimes(4)
  await act(async () => vi.advanceTimersByTimeAsync(29999))
  expect(read).toHaveBeenCalledTimes(4)
  await act(async () => vi.advanceTimersByTimeAsync(1))
  expect(read).toHaveBeenCalledTimes(5)
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
})

it('blocks direct submission until the first subscription list succeeds', async () => {
  const sub = { id: 'existing', target_kind: 'line', target_id: 'U1' }
  let finishList!: (response: Response) => void
  const fetcher = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/lines')) return Response.json([{ id: 'U1', name: 'U1' }])
    if (init?.method === 'POST') return Response.json(sub)
    if (url.endsWith('/subscriptions')) return new Promise<Response>(resolve => { finishList = resolve })
    return Response.json([])
  })
  vi.stubGlobal('fetch', fetcher)
  mountInbox(passenger, '/notifications/subscriptions')
  await screen.findByRole('option', { name: 'U1' })
  fireEvent.change(screen.getByLabelText('Linha'), { target: { value: 'U1' } })
  const form = screen.getByRole('button', { name: 'Subscrever' }).closest('form')!
  fireEvent.submit(form)
  expect(fetcher.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(0)
  await act(async () => finishList(Response.json([])))
  fireEvent.submit(form)
  expect(await screen.findAllByRole('button', { name: /Cancelar.*U1/ })).toHaveLength(1)
})

it('preserves the confirmed subscription list on refresh failure and retries independently', async () => {
  const sub = { id: 'existing', target_kind: 'line', target_id: 'U1' }
  const list = vi.fn()
    .mockResolvedValueOnce(Response.json([sub]))
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(Response.json([]))
  const stream = vi.fn(() => new Response(new ReadableStream({
    start(controller) { controller.enqueue(new TextEncoder().encode(': ready\n\n')) },
  }), { headers: { 'Content-Type': 'text/event-stream' } }))
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/stream')) return stream()
    if (url.endsWith('/subscriptions')) return list()
    if (url.endsWith('/notifications')) return Response.json({ items: [notification], next_since: 'one' })
    if (url.endsWith('since=one')) return Response.json({ items: [], next_since: null })
    return Response.json([])
  }))
  mountInbox(passenger, '/notifications/subscriptions')
  await screen.findByRole('button', { name: /Cancelar.*U1/ })
  const checkpoint = sessionStorage.getItem('metro.passenger.inbox.v1')
  fireEvent.click(screen.getByRole('button', { name: /Atualizar subscri/ }))
  const retry = await screen.findByRole('button', { name: /Voltar a carregar subscri/ })
  expect(screen.getByRole('button', { name: /Cancelar.*U1/ })).toBeTruthy()
  fireEvent.click(retry)
  await waitFor(() => expect(screen.queryByRole('button', { name: /Cancelar.*U1/ })).toBeNull())
  expect(screen.getByText('Ainda não tens subscrições.')).toBeTruthy()
  expect(stream).toHaveBeenCalledOnce()
  expect(sessionStorage.getItem('metro.passenger.inbox.v1')).toBe(checkpoint)
})

it('blocks deletion during refresh and blocks refresh while deletion is pending', async () => {
  const sub = { id: 'existing', target_kind: 'line', target_id: 'U1' }
  let finishRefresh!: (response: Response) => void
  let finishDelete!: (response: Response) => void
  const list = vi.fn().mockResolvedValueOnce(Response.json([sub]))
    .mockImplementationOnce(() => new Promise<Response>(resolve => { finishRefresh = resolve }))
  const remove = vi.fn(() => new Promise<Response>(resolve => { finishDelete = resolve }))
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (init?.method === 'DELETE') return remove()
    if (url.endsWith('/subscriptions')) return list()
    return Response.json([])
  }))
  mountInbox(passenger, '/notifications/subscriptions')
  const cancel = await screen.findByRole('button', { name: /Cancelar.*U1/ })
  const refresh = screen.getByRole('button', { name: /Atualizar subscri/ })
  fireEvent.click(refresh)
  fireEvent.click(cancel)
  expect(remove).not.toHaveBeenCalled()
  await act(async () => finishRefresh(Response.json([sub])))
  fireEvent.click(cancel)
  const blockedRefresh = screen.getByRole<HTMLButtonElement>('button', { name: /Atualizar subscri/ })
  expect(blockedRefresh.disabled).toBe(true)
  fireEvent.click(blockedRefresh)
  expect(list).toHaveBeenCalledTimes(2)
  await act(async () => finishDelete(new Response(null, { status: 204 })))
  expect(screen.queryByRole('button', { name: /Cancelar.*U1/ })).toBeNull()
})

it('ignores a delayed subscription response from another session', async () => {
  let finishOld!: (response: Response) => void
  const oldList = vi.fn(() => new Promise<Response>(resolve => { finishOld = resolve }))
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/subscriptions') && new Headers(init?.headers).get('Authorization') === 'Bearer fixture') return oldList()
    return Response.json([])
  }))
  const page = mountInbox(passenger, '/notifications/subscriptions')
  await waitFor(() => expect(oldList).toHaveBeenCalledOnce())
  const other: AuthContextValue = {
    ...passenger,
    state: { status: 'authenticated', token: 'other', user: { id: 'other', role: 'passenger', email: 'other@example.test' } },
  }
  page.rerender(inboxRoute(other, '/notifications/subscriptions'))
  await act(async () => finishOld(Response.json([{ id: 'old', target_kind: 'line', target_id: 'U1' }])))
  expect(screen.queryByRole('button', { name: /Cancelar.*U1/ })).toBeNull()
})

it('keeps an unread notice on failure and preserves the confirmed retry across replay and reload', async () => {
  const readAt = '2026-12-08T10:01:00Z'
  const markRead = vi.fn().mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(Response.json({ ...notification, read_at: readAt }))
  let emit!: (frame: string) => void
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith('/stream')) return new Response(new ReadableStream({
      start(controller) {
        emit = frame => controller.enqueue(new TextEncoder().encode(frame))
        emit(': ready\n\n')
      },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/subscriptions')) return new Response(null, { status: 503 })
    if (init?.method === 'POST' && url.endsWith('/read')) return markRead()
    if (url.endsWith('/notifications')) return Response.json({ items: [notification], next_since: 'one' })
    if (url.endsWith('since=one')) return Response.json({ items: [], next_since: null })
    return Response.json([])
  }))
  const page = mountInbox()
  const name = { name: 'Marcar como lida' }
  fireEvent.click(await screen.findByRole('button', name))
  await screen.findByText(/guardar a altera/)
  expect(screen.getByRole('button', name)).toBeTruthy()
  fireEvent.click(screen.getByRole('button', name))
  await waitFor(() => expect(screen.queryByRole('button', name)).toBeNull())
  await act(async () => emit('event: notification\ndata: ' + JSON.stringify(notification) + '\n\n'))
  expect(screen.queryByRole('button', name)).toBeNull()
  expect(sessionStorage.getItem('metro.passenger.inbox.v1')).toContain(readAt)
  page.unmount()
  mountInbox(passenger, '/notifications?filter=all')
  expect(await screen.findByText(notification.title)).toBeTruthy()
  expect(screen.queryByRole('button', name)).toBeNull()
}, 5000)

it('shows subscription loading and failure until a successful empty retry', async () => {
  let finishList!: (response: Response) => void
  const listing = vi.fn().mockImplementationOnce(() => new Promise<Response>(resolve => { finishList = resolve }))
    .mockResolvedValueOnce(Response.json([]))
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (url.endsWith('/subscriptions')) return listing()
    return Response.json([])
  }))
  mountInbox(passenger, '/notifications/subscriptions')
  expect(screen.getByText(/A carregar subscri/)).toBeTruthy()
  expect(screen.queryByText(/Ainda não tens subscri/)).toBeNull()
  await act(async () => finishList(new Response(null, { status: 503 })))
  expect(screen.queryByText(/Ainda não tens subscri/)).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: /Voltar a carregar subscri/ }))
  expect(await screen.findByText(/Ainda não tens subscri/)).toBeTruthy()
})

it('opens unread from the bell and keeps live delivery and the All filter across subscriptions', async () => {
  const readNotice = { ...notification, id: 'read-1', title: 'Aviso já lido', read_at: notification.created_at }
  const incoming = { ...notification, id: 'incoming', title: 'Novo aviso em direto' }
  let emit!: (frame: string) => void
  sessionStorage.setItem('metro.passenger.session.v1', JSON.stringify({ token: 'fixture', expiresAt: Date.now() + 60_000 }))
  const request = vi.fn(async (url: string) => {
    if (url.endsWith('/me')) return Response.json({ id: 'passenger', role: 'passenger', email: 'fixture@example.test' })
    if (url.endsWith('/stream')) return new Response(new ReadableStream({
      start(controller) {
        emit = frame => controller.enqueue(new TextEncoder().encode(frame))
        emit(': ready\n\n')
      },
    }), { headers: { 'Content-Type': 'text/event-stream' } })
    if (url.endsWith('/notifications')) return Response.json({ items: [notification, readNotice], next_since: 'first-page' })
    if (url.endsWith('since=first-page')) return Response.json({ items: [], next_since: null })
    return Response.json([])
  })
  vi.stubGlobal('fetch', request)
  render(<MemoryRouter initialEntries={['/notifications?filter=all']}><App /></MemoryRouter>)
  await screen.findByText(readNotice.title)
  fireEvent.click(screen.getByRole('link', { name: 'Notificações por ler' }))
  expect(screen.getByRole('link', { name: 'Por ler (1)' }).getAttribute('aria-current')).toBe('page')
  expect(screen.queryByText(readNotice.title)).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Todas (2)' }))
  fireEvent.click(screen.getByRole('link', { name: 'Gerir subscrições' }))
  await screen.findByRole('heading', { name: 'Gerir subscrições' })
  await act(async () => emit('event: notification\ndata: ' + JSON.stringify(incoming) + '\n\n'))
  fireEvent.click(screen.getByRole('link', { name: 'Voltar às notificações' }))
  expect(screen.getByRole('link', { name: 'Todas (3)' }).getAttribute('aria-current')).toBe('page')
  expect(screen.getByText(incoming.title)).toBeTruthy()
  expect(screen.getByText(readNotice.title)).toBeTruthy()
  expect(request.mock.calls.filter(([url]) => url.endsWith('/stream'))).toHaveLength(1)
})
