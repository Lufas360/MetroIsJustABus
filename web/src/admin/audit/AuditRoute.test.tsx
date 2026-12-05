// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { StrictMode } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import App from '../../App'

vi.mock('../../pages/MapPage', () => ({ default: () => <div>Frota de teste</div> }))

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function openAudit(role: 'admin' | 'operator' | 'passenger') {
  const fetch = vi.fn()
    .mockResolvedValueOnce(Response.json({ access_token: 'test-bearer', expires_in: 3600 }))
    .mockResolvedValueOnce(Response.json({ id: 'account', email: 'staff@example.test', role }))
  vi.stubGlobal('fetch', fetch)
  render(<StrictMode><MemoryRouter initialEntries={['/admin/audit']}><App /></MemoryRouter></StrictMode>)
  return fetch
}

function signIn() {
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'staff@example.test' } })
  fireEvent.change(screen.getByLabelText('Palavra-passe'), { target: { value: 'fixture-password' } })
  fireEvent.click(screen.getByRole('button', { name: 'Entrar' }))
}

it.each(['operator', 'passenger'] as const)('makes no audit call anonymously or as %s on a direct link', async role => {
  const fetch = openAudit(role)
  screen.getByRole('heading', { name: 'Entrar na operação' })
  expect(fetch).not.toHaveBeenCalled()
  signIn()
  expect((await screen.findByRole('alert')).textContent).toContain('permissão')
  expect(screen.queryByRole('link', { name: 'Registo de auditoria' })).toBeNull()
  expect(fetch).toHaveBeenCalledTimes(2)
})

it('purges visible rows and returns to sign-in when a continuation returns 401', async () => {
  const fetch = openAudit('admin')
  fetch.mockResolvedValueOnce(Response.json({
    items: [{ id: 1, occurred_at: '2026-10-25T00:30:01Z', occurred_at_local: '2026-10-25T01:30:01+01:00',
      kind: 'sign_in', actor: { kind: 'account', id: 'private-test-row' } }],
    next_cursor: 'cursor',
  }))
  fetch.mockResolvedValueOnce(Response.json({ error: 'unauthenticated' }, { status: 401 }))
  signIn()
  await screen.findByText('account · private-test-row')
  expect(fetch.mock.calls[2][0]).toBe('/api/v1/admin/audit')
  expect(fetch.mock.calls[2][1].headers.get('Authorization')).toBe('Bearer test-bearer')
  fireEvent.click(screen.getByRole('button', { name: 'Página seguinte' }))
  expect((await screen.findByRole('alert')).textContent).toContain('A sessão expirou')
  expect(screen.queryByText('account · private-test-row')).toBeNull()
  expect(screen.queryByRole('link', { name: 'Registo de auditoria' })).toBeNull()
})

it('clears audit data when the local session expires while the page is open', async () => {
  const started = Date.now()
  const clock = vi.spyOn(Date, 'now').mockReturnValue(started)
  const fetch = openAudit('admin')
  fetch.mockResolvedValueOnce(Response.json({
    items: [{ id: 1, occurred_at: '2026-10-25T00:30:01Z', occurred_at_local: '2026-10-25T01:30:01+01:00',
      kind: 'sign_in', actor: { kind: 'account', id: 'private-test-row' } }],
  }))
  signIn()
  await screen.findByText('account · private-test-row')
  clock.mockReturnValue(started + 3600000)
  fireEvent(document, new Event('visibilitychange'))
  expect((await screen.findByRole('alert')).textContent).toContain('A sessão expirou')
  expect(screen.queryByText('account · private-test-row')).toBeNull()
  expect(fetch).toHaveBeenCalledTimes(3)
})
