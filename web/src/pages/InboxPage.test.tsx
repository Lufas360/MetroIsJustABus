// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { AuthContext, type AuthContextValue } from '../auth/context'
import InboxPage from './InboxPage'

afterEach(() => {
  cleanup()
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
  render(<MemoryRouter><AuthContext.Provider value={passenger}><InboxPage /></AuthContext.Provider></MemoryRouter>)

  expect(await screen.findAllByText(notification.title)).toHaveLength(1)
  await waitFor(() => expect(fetcher.mock.calls.some(([url]) => url.endsWith('since=two'))).toBe(true))
  expect(screen.getAllByText(notification.title)).toHaveLength(1)
  fireEvent.click(screen.getByRole('button', { name: 'Marcar como lida' }))
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Marcar como lida' })).toBeNull())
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
  render(<MemoryRouter><AuthContext.Provider value={staff}><InboxPage /></AuthContext.Provider></MemoryRouter>)
  expect(screen.queryByRole('heading', { name: 'Caixa de entrada' })).toBeNull()
  expect(fetcher).not.toHaveBeenCalled()
})
