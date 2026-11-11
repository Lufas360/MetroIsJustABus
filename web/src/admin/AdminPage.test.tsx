// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'
import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import AdminPage from './AdminPage'
import type { Device } from './api'

vi.mock('../pages/MapPage', () => ({ default: () => <div>Frota de teste</div> }))
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); window.localStorage.clear() })
function response(value: unknown, status = 200) { return new Response(status === 204 ? null : JSON.stringify(value), { status, headers: { 'Content-Type': 'application/json' } }) }
function backend(role: 'admin' | 'operator' | 'passenger', failIssue = false) {
  const devices: Device[] = []
  const fetch = vi.fn(async (path: string, init: RequestInit = {}) => {
    if (path === '/api/v1/auth/login') return response({ access_token: 'in-memory-test-session' })
    if (path === '/api/v1/auth/me') return response({ id: 'account', email: 'staff@example.test', role })
    if (path === '/api/v1/admin/devices' && init.method === 'GET') return response(devices)
    if (path === '/api/v1/admin/devices') {
      const body = JSON.parse(init.body as string)
      const device = { ...body, disabled: false, keys: [] }
      devices.push(device)
      return response(device, 201)
    }
    if (path.endsWith('/keys')) {
      if (failIssue) throw new TypeError('offline')
      devices[0].keys.push({ key_id: 'key-1', key_hint: 'mk_…test', created_at: '2026-11-11T10:00:00Z', revoked_at: null })
      return response({ key_id: 'key-1', key_hint: 'mk_…test', key: 'mk_one-time-fixture-only' }, 201)
    }
    if (path.endsWith('/revoke')) { devices[0].keys[0].revoked_at = '2026-11-11T10:01:00Z'; return response(null, 204) }
    if (path.endsWith('/disable')) { devices[0].disabled = true; return response(null, 204) }
    throw new Error(`Unexpected request ${path}`)
  })
  vi.stubGlobal('fetch', fetch)
  return fetch
}
async function signIn() {
  const user = userEvent.setup()
  render(<AdminPage />)
  await user.type(screen.getByLabelText('Email'), 'staff@example.test')
  await user.type(screen.getByLabelText('Palavra-passe'), 'fixture-password')
  await user.click(screen.getByRole('button', { name: 'Entrar' }))
  return user
}
async function register(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: 'Dispositivos e chaves' }))
  await user.type(screen.getByLabelText('Identificador'), 'bus-ui-01')
  await user.type(screen.getByLabelText('Nome'), 'Bus UI 01')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Registar dispositivo' }) as HTMLButtonElement).disabled).toBe(false))
  await user.click(screen.getByRole('button', { name: 'Registar dispositivo' }))
  return await screen.findByRole('heading', { name: 'Bus UI 01' })
}

it('refuses passenger accounts before rendering staff features', async () => {
  backend('passenger')
  await signIn()
  expect((await screen.findByRole('alert')).textContent).toContain('permissão')
  expect(screen.queryByRole('button', { name: 'Dispositivos e chaves' })).toBeNull()
  expect((screen.getByLabelText('Palavra-passe') as HTMLInputElement).value).toBe('')
})

it('operators see the fleet and cannot enter device management', async () => {
  const fetch = backend('operator')
  const user = await signIn()
  await screen.findByText('Frota de teste')
  expect(screen.queryByRole('button', { name: 'Dispositivos e chaves' })).toBeNull()
  expect(fetch.mock.calls.some(([path]) => path.includes('/admin/devices'))).toBe(false)
  await user.click(screen.getByRole('button', { name: 'Terminar sessão' }))
  expect(screen.getByRole('heading', { name: 'Entrar na operação' })).toBeTruthy()
  expect(window.localStorage.length).toBe(0)
})

it('admins register, issue once, preserve the shown key through refresh, revoke and disable', async () => {
  backend('admin')
  vi.spyOn(window, 'confirm').mockReturnValue(true)
  const user = await signIn()
  const heading = await register(user)
  const card = within(heading.closest('article')!)
  await waitFor(() => expect((card.getByRole('button', { name: 'Emitir chave' }) as HTMLButtonElement).disabled).toBe(false))
  await user.click(card.getByRole('button', { name: 'Emitir chave' }))
  await screen.findByText('mk_one-time-fixture-only')
  expect((card.getByRole('button', { name: 'Emitir chave' }) as HTMLButtonElement).disabled).toBe(true)
  await waitFor(() => expect((screen.getByRole('button', { name: 'Atualizar lista' }) as HTMLButtonElement).disabled).toBe(false))
  await user.click(screen.getByRole('button', { name: 'Atualizar lista' }))
  expect(screen.getByText('mk_one-time-fixture-only')).toBeTruthy()
  await user.click(screen.getByRole('button', { name: 'Já guardei — ocultar chave' }))
  expect(screen.queryByText('mk_one-time-fixture-only')).toBeNull()
  await waitFor(() => expect((card.getByRole('button', { name: 'Revogar chave' }) as HTMLButtonElement).disabled).toBe(false))
  await user.click(card.getByRole('button', { name: 'Revogar chave' }))
  await waitFor(() => expect(card.queryByRole('button', { name: 'Revogar chave' })).toBeNull())
  await user.click(card.getByRole('button', { name: 'Desativar dispositivo' }))
  await waitFor(() => expect(card.getByText(/Desativado/)).toBeTruthy())
  expect(card.queryByRole('button', { name: 'Emitir chave' })).toBeNull()
  expect(window.localStorage.length).toBe(0)
})

it('does not repeat an uncertain key issuance and tells the administrator to refresh', async () => {
  const fetch = backend('admin', true)
  const user = await signIn()
  const heading = await register(user)
  const card = within(heading.closest('article')!)
  await waitFor(() => expect((card.getByRole('button', { name: 'Emitir chave' }) as HTMLButtonElement).disabled).toBe(false))
  await user.click(card.getByRole('button', { name: 'Emitir chave' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Atualize a lista')
  expect(fetch.mock.calls.filter(([path]) => path.endsWith('/keys'))).toHaveLength(1)
})

it('shows invalid login credentials as a sign-in error and clears the password', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => response({ error: 'invalid_credentials', message: 'invalid credentials' }, 401)))
  await signIn()
  expect((await screen.findByRole('alert')).textContent).toContain('Email ou palavra-passe inválidos')
  expect((screen.getByLabelText('Palavra-passe') as HTMLInputElement).value).toBe('')
  expect(screen.queryByText('Frota de teste')).toBeNull()
})
