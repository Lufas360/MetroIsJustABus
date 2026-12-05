// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import AuthProvider from './AuthProvider'
import { useAuth } from './context'
import LoginPage from '../pages/LoginPage'
import AccountPage from '../pages/AccountPage'
import { api } from '../api/client'

const key = 'metro.passenger.session.v1'
const profile = { id: 'account-fixture', email: 'passenger@metro.test', role: 'passenger' }
const answer = { access_token: 'fixture-access', token_type: 'Bearer', expires_in: 3600 }
const response = (data: unknown, status = 200, headers = {}) => new Response(JSON.stringify(data), { status, headers })
function server(handle: (path: string, init: RequestInit) => Response | Promise<Response> = (path) => response(path.endsWith('/login') ? answer : profile)) {
  const mock = vi.fn((path: string, init: RequestInit) => Promise.resolve(handle(path, init)))
  vi.stubGlobal('fetch', mock)
  return mock
}
function Controls() {
  const auth = useAuth()
  return <button onClick={auth.logout}>Cancelar sessão</button>
}
function mount(path = '/login') {
  return render(<MemoryRouter initialEntries={[path]}><AuthProvider><Controls /><Routes>
    <Route path="/login" element={<LoginPage />} /><Route path="/account" element={<AccountPage />} />
  </Routes></AuthProvider></MemoryRouter>)
}
function submit() {
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'passenger@metro.test' } })
  fireEvent.change(screen.getByLabelText('Palavra-passe'), { target: { value: ' fixture password ' } })
  fireEvent.submit(screen.getByRole('button', { name: 'Entrar' }).closest('form')!)
}
function stored(expiresAt = Date.now() + 60000) { sessionStorage.setItem(key, JSON.stringify({ token: 'stored-fixture', expiresAt })) }
beforeEach(() => { sessionStorage.clear() })
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); sessionStorage.clear() })

describe('passenger sign-in (FR-42, FR-43, NFR-03)', () => {
  it('logs in, validates /me, keeps passwords out of storage, and leaves public requests anonymous', async () => {
    const fetch = server((path) => response(path.endsWith('/login') ? answer : path.endsWith('/lines') ? [] : profile))
    mount()
    submit()
    await screen.findByRole('heading', { name: 'A minha conta' })
    expect(screen.getByText(profile.email)).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Planear viagem' }).getAttribute('href')).toBe('/journeys')
    expect(screen.queryByRole('link', { name: 'Abrir área de operação' })).toBeNull()
    const [path, init] = fetch.mock.calls[0]
    expect(path).toBe('/api/v1/auth/login')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ email: profile.email, password: ' fixture password ' })
    expect((fetch.mock.calls[1][1].headers as Record<string, string>).Authorization).toBe('Bearer fixture-access')
    expect(sessionStorage.getItem(key)).not.toContain('password')
    expect(localStorage.getItem(key)).toBeNull()
    expect(document.body.textContent).not.toContain('fixture-access')
    await api.lines()
    expect((fetch.mock.calls[2][1].headers as Record<string, string>).Authorization).toBeUndefined()
    fireEvent.click(screen.getByRole('button', { name: 'Terminar sessão' }))
    await screen.findByRole('heading', { name: 'Iniciar sessão' })
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it.each(['operator', 'admin'])('offers the operations link after verifying the %s role', async role => {
    stored()
    server(() => response({ ...profile, role }))
    mount('/account')
    const link = await screen.findByRole('link', { name: 'Abrir área de operação' })
    expect(link.getAttribute('href')).toBe('/admin')
  })

  it('keeps the password hidden by default and lets the user reveal it', () => {
    mount()
    const input = screen.getByLabelText('Palavra-passe') as HTMLInputElement
    expect(input.type).toBe('password')
    fireEvent.click(screen.getByRole('button', { name: 'Mostrar palavra-passe' }))
    expect(input.type).toBe('text')
    fireEvent.click(screen.getByRole('button', { name: 'Ocultar palavra-passe' }))
    expect(input.type).toBe('password')
  })

  it('restores a stored tab session by validating it before showing the profile', async () => {
    stored()
    const fetch = server()
    mount('/account')
    expect(screen.getByText('A confirmar a sessão…')).toBeTruthy()
    expect(screen.queryByText(profile.email)).toBeNull()
    await screen.findByText(profile.email)
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(fetch.mock.calls[0][0]).toBe('/api/v1/auth/me')
    expect((fetch.mock.calls[0][1].headers as Record<string, string>).Authorization).toBe('Bearer stored-fixture')
  })

  it('clears an invalid session on /me 401 without displaying server details', async () => {
    stored()
    server(() => response({ message: 'private internal text' }, 401))
    mount('/account')
    await screen.findByRole('heading', { name: 'Iniciar sessão' })
    expect(screen.getByRole('alert').textContent).toContain('A sessão terminou')
    expect(document.body.textContent).not.toContain('private internal')
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it('treats a restore 503 as unavailable and recovers through a manual /me retry', async () => {
    stored()
    let failed = true
    const fetch = server(() => failed ? response({}, 503) : response(profile))
    mount('/account')
    await screen.findByRole('alert')
    expect(screen.queryByText(profile.email)).toBeNull()
    expect(sessionStorage.getItem(key)).toBeTruthy()
    failed = false
    fireEvent.click(screen.getByRole('button', { name: 'Tentar novamente' }))
    await screen.findByText(profile.email)
    expect(fetch.mock.calls.every(([path]) => path.endsWith('/me'))).toBe(true)
  })

  it.each([401, 422, 503])('handles login %s without storing a token or automatically retrying', async (status) => {
    const fetch = server(() => response({ message: 'do not echo credentials' }, status))
    mount()
    submit()
    const error = await screen.findByRole('alert')
    expect(error.textContent).toContain(status === 401 ? 'incorretos' : status === 422 ? 'Verifica' : 'Não foi possível')
    expect(error.textContent).not.toContain('do not echo')
    expect((screen.getByLabelText('Palavra-passe') as HTMLInputElement).value).toBe('')
    expect(sessionStorage.getItem(key)).toBeNull()
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('honors Retry-After before permitting another manual attempt', async () => {
    vi.useFakeTimers()
    let limited = true
    const fetch = server((path) => limited ? response({}, 429, { 'Retry-After': '2' }) : response(path.endsWith('/login') ? answer : profile))
    mount()
    await act(async () => submit())
    expect((screen.getByRole('button', { name: 'Entrar' }) as HTMLButtonElement).disabled).toBe(true)
    await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
    expect((screen.getByRole('button', { name: 'Entrar' }) as HTMLButtonElement).disabled).toBe(false)
    expect(fetch).toHaveBeenCalledTimes(1)
    limited = false
    await act(async () => submit())
    expect(screen.getByRole('heading', { name: 'A minha conta' })).toBeTruthy()
  })

  it('blocks double submission and ignores a late login after local sign-out', async () => {
    let finish!: (value: Response) => void
    const fetch = server(() => new Promise((resolve) => { finish = resolve }))
    mount()
    const form = screen.getByRole('button', { name: 'Entrar' }).closest('form')!
    submit()
    fireEvent.submit(form)
    expect(fetch).toHaveBeenCalledTimes(1)
    const signal = fetch.mock.calls[0][1].signal!
    fireEvent.click(screen.getByRole('button', { name: 'Cancelar sessão' }))
    await act(async () => finish(response(answer)))
    expect(signal.aborted).toBe(true)
    expect(screen.getByRole('heading', { name: 'Iniciar sessão' })).toBeTruthy()
    expect(sessionStorage.getItem(key)).toBeNull()
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('does not restore a profile after sign-out during /me', async () => {
    stored()
    let finish!: (value: Response) => void
    server(() => new Promise((resolve) => { finish = resolve }))
    mount('/account')
    await act(async () => { await Promise.resolve() })
    fireEvent.click(screen.getByRole('button', { name: 'Cancelar sessão' }))
    await act(async () => finish(response(profile)))
    expect(screen.queryByText(profile.email)).toBeNull()
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it('expires the session locally and on focus after a clock jump', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-11-15T12:00:00Z'))
    stored(Date.now() + 10000)
    server()
    mount('/account')
    await act(async () => { await vi.advanceTimersByTimeAsync(0) })
    expect(screen.getByText(profile.email)).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Planear viagem' }).getAttribute('href')).toBe('/journeys')
    expect(screen.queryByRole('link', { name: 'Abrir área de operação' })).toBeNull()
    vi.setSystemTime(new Date('2026-11-15T13:00:00Z'))
    act(() => window.dispatchEvent(new Event('focus')))
    expect(screen.getByRole('heading', { name: 'Iniciar sessão' })).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain('A sessão terminou')
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it('times out a stalled login and aborts transport on unmount', async () => {
    vi.useFakeTimers()
    const fetch = server(() => new Promise(() => {}))
    const view = mount()
    submit()
    await act(async () => { await vi.advanceTimersByTimeAsync(10000) })
    expect(screen.getByRole('alert').textContent).toContain('demorou demasiado')
    expect(fetch.mock.calls[0][1].signal?.aborted).toBe(true)
    submit()
    const signal = fetch.mock.calls[1][1].signal!
    view.unmount()
    expect(signal.aborted).toBe(true)
    await act(async () => { await vi.advanceTimersByTimeAsync(10000) })
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it('clears a restored session automatically at its deadline', async () => {
    vi.useFakeTimers()
    stored(Date.now() + 1000)
    server()
    mount('/account')
    await act(async () => { await vi.advanceTimersByTimeAsync(0) })
    expect(screen.getByText(profile.email)).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Planear viagem' }).getAttribute('href')).toBe('/journeys')
    expect(screen.queryByRole('link', { name: 'Abrir área de operação' })).toBeNull()
    await act(async () => { await vi.advanceTimersByTimeAsync(1000) })
    expect(screen.getByRole('heading', { name: 'Iniciar sessão' })).toBeTruthy()
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it.each([['operator', 'Operador'], ['admin', 'Administrador']])('uses the verified %s profile without inventing permissions', async (role, label) => {
    server((path) => response(path.endsWith('/login') ? answer : { ...profile, role }))
    mount()
    submit()
    expect(await screen.findByText(label)).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'A minha conta' })).toBeTruthy()
  })

  it.each(['null', '{broken', '{"token":"old","expiresAt":0}'])('discards invalid or expired browser data: %s', (raw) => {
    sessionStorage.setItem(key, raw)
    const fetch = server()
    mount()
    expect(screen.getByRole('heading', { name: 'Iniciar sessão' })).toBeTruthy()
    expect(sessionStorage.getItem(key)).toBeNull()
    expect(fetch).not.toHaveBeenCalled()
  })

  it('permits a validated in-memory session if browser storage is unavailable', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('unavailable') })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('unavailable') })
    server()
    mount()
    submit()
    await screen.findByText(profile.email)
    expect(screen.getByRole('heading', { name: 'A minha conta' })).toBeTruthy()
  })

  it('refuses a malformed token response before calling /me', async () => {
    const fetch = server(() => response({ ...answer, token_type: 'Other' }))
    mount()
    submit()
    await screen.findByRole('alert')
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(sessionStorage.getItem(key)).toBeNull()
  })
})
