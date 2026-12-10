// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import AdminPage from './AdminPage'
import type { Device } from './devices/api'

vi.mock('../pages/MapPage', () => ({ default: () => <div>Frota de teste</div> }))

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function backend(role: 'admin' | 'operator' | 'passenger', failIssue = false) {
  const devices: Device[] = []
  const fetch = vi.fn(async (path: string, init: RequestInit) => {
    if (path === '/api/v1/auth/login') return Response.json({ access_token: 'test-bearer', expires_in: 3600 })
    if (path === '/api/v1/auth/me') return Response.json({ id: 'account', email: 'staff@example.test', role })
    if (path === '/api/v1/admin/devices' && init.method === 'GET') return Response.json(devices)
    if (path === '/api/v1/admin/devices') {
      const device = { ...JSON.parse(init.body as string), disabled: false, keys: [] }
      devices.push(device)
      return Response.json(device, { status: 201 })
    }
    if (path.endsWith('/keys')) {
      if (failIssue) throw new TypeError('offline')
      devices[0].keys.push({ key_id: 'key-1', key_hint: 'key hint', created_at: '2026-11-11T10:00:00Z', revoked_at: null })
      return Response.json({ key_id: 'key-1', key_hint: 'key hint', key: 'one-time-fixture' }, { status: 201 })
    }
    if (path.endsWith('/revoke')) devices[0].keys[0].revoked_at = '2026-11-11T10:01:00Z'
    else if (path.endsWith('/disable')) devices[0].disabled = true
    else throw new Error(`Unexpected request ${path}`)
    return new Response(null, { status: 204 })
  })
  vi.stubGlobal('fetch', fetch)
  return fetch
}

function signIn() {
  render(<MemoryRouter initialEntries={['/admin']}>
    <Routes><Route path="/admin/*" element={<AdminPage sections={[]} />} /></Routes>
  </MemoryRouter>)
}

function submit() {
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'staff@example.test' } })
  fireEvent.change(screen.getByLabelText('Palavra-passe'), { target: { value: 'fixture-password' } })
  fireEvent.click(screen.getByRole('button', { name: 'Entrar' }))
}

async function registerBus() {
  fireEvent.click(await screen.findByRole('link', { name: 'Dispositivos e chaves' }))
  await screen.findByText('Sem dispositivos registados.')
  fireEvent.change(screen.getByLabelText('Identificador'), { target: { value: 'bus-ui-01' } })
  fireEvent.change(screen.getByLabelText('Nome'), { target: { value: 'Bus UI 01' } })
  fireEvent.click(screen.getByRole('button', { name: 'Registar dispositivo' }))
  return await screen.findByRole('heading', { name: 'Bus UI 01' })
}

it('refuses passenger accounts and clears the password', async () => {
  backend('passenger')
  signIn()
  const password = screen.getByLabelText<HTMLInputElement>('Palavra-passe')
  expect(password.type).toBe('password')
  fireEvent.click(screen.getByRole('button', { name: 'Mostrar palavra-passe' }))
  expect(password.type).toBe('text')
  fireEvent.click(screen.getByRole('button', { name: 'Ocultar palavra-passe' }))
  expect(password.type).toBe('password')
  submit()
  expect((await screen.findByRole('alert')).textContent).toContain('permissão')
  expect(screen.queryByRole('link', { name: 'Dispositivos e chaves' })).toBeNull()
  expect(screen.queryByRole('link', { name: 'Validador' })).toBeNull()
  expect((screen.getByLabelText('Palavra-passe') as HTMLInputElement).value).toBe('')
})

it('preserves the operator fleet and logs out without persistent storage', async () => {
  const fetch = backend('operator')
  signIn()
  submit()
  await screen.findByText('Frota de teste')
  expect(screen.getByRole('link', { name: 'Validador' }).getAttribute('href')).toBe('/admin/validator')
  expect(screen.queryByRole('link', { name: 'Dispositivos e chaves' })).toBeNull()
  expect(fetch.mock.calls.some(([path]) => path.includes('/admin/devices'))).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: 'Terminar sessão' }))
  expect(screen.getByRole('heading', { name: 'Entrar na operação' })).toBeTruthy()
  expect(window.localStorage.length).toBe(0)
  expect(window.sessionStorage.length).toBe(0)
})

it('registers bus and linked validator, issues once, preserves the key on refresh, revokes and disables', async () => {
  const fetch = backend('admin')
  vi.spyOn(window, 'confirm').mockReturnValue(true)
  signIn()
  submit()
  const heading = await registerBus()
  const card = within(heading.closest('article')!)
  fireEvent.change(screen.getByLabelText('Identificador'), { target: { value: 'validator-ui-01' } })
  fireEvent.change(screen.getByLabelText('Nome'), { target: { value: 'Validator UI 01' } })
  fireEvent.change(screen.getByLabelText('Tipo'), { target: { value: 'validator' } })
  fireEvent.change(screen.getByLabelText('Autocarro associado'), { target: { value: 'bus-ui-01' } })
  fireEvent.click(screen.getByRole('button', { name: 'Registar dispositivo' }))
  await screen.findByRole('heading', { name: 'Validator UI 01' })
  const writes = fetch.mock.calls.filter(([path, init]) => path === '/api/v1/admin/devices' && init.method === 'POST')
  expect(JSON.parse(writes[1][1].body as string)).toMatchObject({ device_type: 'validator', bus_id: 'bus-ui-01' })

  fireEvent.click(card.getByRole('button', { name: 'Emitir chave' }))
  await screen.findByText('one-time-fixture')
  expect((card.getByRole('button', { name: 'Emitir chave' }) as HTMLButtonElement).disabled).toBe(true)
  await waitFor(() => expect((screen.getByRole('button', { name: 'Atualizar lista' }) as HTMLButtonElement).disabled).toBe(false))
  fireEvent.click(screen.getByRole('button', { name: 'Atualizar lista' }))
  expect(screen.getByText('one-time-fixture')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Já guardei — ocultar chave' }))
  expect(screen.queryByText('one-time-fixture')).toBeNull()

  await waitFor(() => expect((card.getByRole('button', { name: 'Revogar chave' }) as HTMLButtonElement).disabled).toBe(false))
  fireEvent.click(card.getByRole('button', { name: 'Revogar chave' }))
  await waitFor(() => expect(card.queryByRole('button', { name: 'Revogar chave' })).toBeNull())
  fireEvent.click(card.getByRole('button', { name: 'Desativar dispositivo' }))
  await waitFor(() => expect(card.getByText(/Desativado/)).toBeTruthy())
  expect(card.queryByRole('button', { name: 'Emitir chave' })).toBeNull()
})

it('never retries uncertain issuance and requires refreshing before another mutation', async () => {
  const fetch = backend('admin', true)
  signIn()
  submit()
  const heading = await registerBus()
  const card = within(heading.closest('article')!)
  fireEvent.click(card.getByRole('button', { name: 'Emitir chave' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Atualize a lista')
  expect((card.getByRole('button', { name: 'Emitir chave' }) as HTMLButtonElement).disabled).toBe(true)
  expect(fetch.mock.calls.filter(([path]) => path.endsWith('/keys'))).toHaveLength(1)
})

it('shows invalid credentials without rendering staff content', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => Response.json({ error: 'invalid_credentials' }, { status: 401 })))
  signIn()
  submit()
  expect((await screen.findByRole('alert')).textContent).toContain('Email ou palavra-passe inválidos')
  expect((screen.getByLabelText('Palavra-passe') as HTMLInputElement).value).toBe('')
  expect(screen.queryByText('Frota de teste')).toBeNull()
})

it('keeps staff navigation visible and requires a separate device key in the validator', async () => {
  const fetcher = backend('operator')
  signIn()
  submit()
  const menu = await screen.findByRole('navigation', { name: 'Áreas de operação' })
  fireEvent.click(within(menu).getByRole('link', { name: 'Validador' }))
  await screen.findByRole('heading', { name: 'Configurar validador' })
  expect(within(menu).getByRole('link', { name: 'Validador' }).getAttribute('aria-current')).toBe('page')
  expect(within(menu).getByRole('link', { name: 'Frota' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Validar' })).toBeNull()
  expect(fetcher.mock.calls.some(([url]) => url === '/api/v1/validations')).toBe(false)

  fetcher.mockImplementationOnce(async (url, init) => {
    expect(url).toBe('/api/v1/validations')
    expect(new Headers(init.headers).get('X-Device-Key')).toBe('invalid-fixture-key')
    expect(new Headers(init.headers).get('Authorization')).toBeNull()
    return Response.json({ error: 'unauthenticated' }, { status: 401 })
  })
  fireEvent.change(screen.getByLabelText('Chave do dispositivo'), { target: { value: 'invalid-fixture-key' } })
  fireEvent.click(screen.getByRole('button', { name: 'Guardar chave' }))
  fireEvent.change(screen.getByLabelText('Código do bilhete'), { target: { value: 'fixture-ticket' } })
  fireEvent.click(screen.getByRole('button', { name: 'Validar' }))
  await screen.findByText(/A chave foi recusada/)
  expect(screen.queryByRole('heading', { name: 'Aceite' })).toBeNull()
  expect(within(menu).getByRole('link', { name: 'Validador' }).getAttribute('aria-current')).toBe('page')
})
