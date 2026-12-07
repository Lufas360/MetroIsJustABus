// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import AuthProvider from '../auth/AuthProvider'
import RegisterPage from './RegisterPage'
import LoginPage from './LoginPage'
import AccountPage from './AccountPage'

const key = 'metro.passenger.session.v1'
const profile = { id: 'new-passenger', email: 'new@metro.test', role: 'passenger' }
const password = 'new fixture secret'
const response = (data: unknown, status = 201, headers = {}) => new Response(JSON.stringify(data), { status, headers })
function server(handle: (path: string, init: RequestInit) => Response | Promise<Response> = () => response(profile)) {
  const fetch = vi.fn((path: string, init: RequestInit) => Promise.resolve(handle(path, init)))
  vi.stubGlobal('fetch', fetch)
  return fetch
}
function mount() {
  return render(<MemoryRouter initialEntries={['/register']}><AuthProvider><Routes>
    <Route path="/register" element={<RegisterPage />} /><Route path="/login" element={<LoginPage />} /><Route path="/account" element={<AccountPage />} />
  </Routes></AuthProvider></MemoryRouter>)
}
function fill(secret = password, confirmation = secret) {
  fireEvent.change(screen.getByLabelText('Email', { exact: true }), { target: { value: profile.email } })
  fireEvent.change(screen.getByLabelText('Palavra-passe', { exact: true }), { target: { value: secret } })
  fireEvent.change(screen.getByLabelText('Confirmar palavra-passe'), { target: { value: confirmation } })
}
function submit() { fireEvent.submit(screen.getByRole('button', { name: 'Criar conta' }).closest('form')!) }
beforeEach(() => sessionStorage.clear())
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); sessionStorage.clear() })

describe('passenger self-registration (FR-42, FR-43, NFR-03)', () => {
  it('posts only email/password, then opens sign-in with confirmation and an empty password', async () => {
    const fetch = server()
    mount()
    fill()
    submit()
    await screen.findByRole('heading', { name: 'Iniciar sessão' })
    expect(screen.getByRole('status').textContent).toContain('Conta criada')
    expect((screen.getByLabelText('Email', { exact: true }) as HTMLInputElement).value).toBe(profile.email)
    expect((screen.getByLabelText('Palavra-passe', { exact: true }) as HTMLInputElement).value).toBe('')
    expect(fetch).toHaveBeenCalledTimes(1)
    const [path, init] = fetch.mock.calls[0]
    expect(path).toBe('/api/v1/auth/register')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ email: profile.email, password })
    expect((init.headers as Record<string, string>).Authorization).toBeUndefined()
    expect(init.credentials).toBe('omit')
    expect(sessionStorage.getItem(key)).toBeNull()
    expect(document.body.textContent).not.toContain(password)
  })

  it.each([['short', 'short', '10 e 128'], [password, 'other fixture', 'não coincidem'], ['😀'.repeat(129), '😀'.repeat(129), '10 e 128']])('validates local password rules without POST: %s', (secret, confirmation, text) => {
    const fetch = server()
    mount()
    fill(secret, confirmation)
    submit()
    expect(screen.getByRole('alert').textContent).toContain(text)
    expect(fetch).not.toHaveBeenCalled()
  })

  it('counts Unicode code points like the backend and does not invent composition rules', async () => {
    const fetch = server()
    mount()
    fill('😀'.repeat(128))
    submit()
    await screen.findByRole('heading', { name: 'Iniciar sessão' })
    expect(JSON.parse(String(fetch.mock.calls[0][1].body)).password).toBe('😀'.repeat(128))
  })

  it.each([
    ['password is too common', 'demasiado comum'],
    ['password must not be your email address or its local part', 'parte antes do @'],
    ['password must be 10 to 128 characters', '10 e 128'],
    ['new server rule with private text', 'não cumpre as regras'],
  ])('translates weak_password feedback without echoing raw server data: %s', async (message, text) => {
    server(() => response({ error: 'weak_password', message }, 422))
    mount()
    fill()
    submit()
    const error = await screen.findByRole('alert')
    expect(error.textContent).toContain(text)
    expect(error.textContent).not.toContain(message)
    expect((screen.getByLabelText('Palavra-passe', { exact: true }) as HTMLInputElement).value).toBe('')
    expect((screen.getByLabelText('Confirmar palavra-passe') as HTMLInputElement).value).toBe('')
  })

  it.each([[409, 'já está registado'], [422, 'Verifica os dados'], [503, 'Não foi possível confirmar']])('handles %s and does not retry account creation automatically', async (status, text) => {
    const fetch = server(() => response({ error: status === 409 ? 'email_taken' : 'invalid_request', message: password }, status as number))
    mount()
    fill()
    submit()
    const error = await screen.findByRole('alert')
    expect(error.textContent).toContain(String(text))
    expect(error.textContent).not.toContain(password)
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(sessionStorage.getItem(key)).toBeNull()
    if (status === 409) {
      fireEvent.click(screen.getByRole('link', { name: 'Iniciar sessão' }))
      await screen.findByRole('heading', { name: 'Iniciar sessão' })
      expect((screen.getByLabelText('Email', { exact: true }) as HTMLInputElement).value).toBe(profile.email)
      expect(screen.queryByText(/Conta criada/)).toBeNull()
    }
  })

  it.each([[200, 'passenger'], [201, 'admin'], [201, 'operator']])('requires the exact 201 passenger response (%s/%s)', async (status, role) => {
    server(() => response({ ...profile, role }, status as number))
    mount()
    fill()
    submit()
    expect((await screen.findByRole('alert')).textContent).toContain('Não foi possível confirmar')
    expect(screen.getByRole('heading', { name: 'Criar conta' })).toBeTruthy()
    expect(sessionStorage.getItem(key)).toBeNull()
  })

  it('prevents duplicates and aborts on leaving without a late redirect or session', async () => {
    let finish!: (value: Response) => void
    const fetch = server(() => new Promise((resolve) => { finish = resolve }))
    const view = mount()
    fill()
    const form = screen.getByRole('button', { name: 'Criar conta' }).closest('form')!
    submit()
    fireEvent.submit(form)
    expect(fetch).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('link', { name: 'Iniciar sessão' }))
    await screen.findByRole('heading', { name: 'Iniciar sessão' })
    expect(fetch.mock.calls[0][1].signal?.aborted).toBe(true)
    await act(async () => finish(response(profile)))
    expect(screen.queryByText(/Conta criada/)).toBeNull()
    expect(sessionStorage.getItem(key)).toBeNull()
    view.unmount()
  })

  it('respects Retry-After even when the response follows a long pending request', async () => {
    vi.useFakeTimers()
    let finish!: (value: Response) => void
    const fetch = server(() => new Promise((resolve) => { finish = resolve }))
    mount()
    fill()
    submit()
    await act(async () => { await vi.advanceTimersByTimeAsync(5000) })
    await act(async () => finish(response({}, 429, { 'Retry-After': '2' })))
    expect(screen.getByRole('status').textContent).toContain('2 s')
    expect((screen.getByRole('button', { name: 'Criar conta' }) as HTMLButtonElement).disabled).toBe(true)
    fill()
    submit()
    expect(fetch).toHaveBeenCalledTimes(1)
    await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
    expect((screen.getByRole('button', { name: 'Criar conta' }) as HTMLButtonElement).disabled).toBe(false)
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('reports an uncertain outcome after timeout instead of claiming that no account was created', async () => {
    vi.useFakeTimers()
    const fetch = server(() => new Promise(() => {}))
    mount()
    fill()
    submit()
    await act(async () => { await vi.advanceTimersByTimeAsync(10000) })
    expect(screen.getByRole('alert').textContent).toContain('Podes tentar iniciar sessão')
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(fetch.mock.calls[0][1].signal?.aborted).toBe(true)
  })

  it('restores an existing signed-in account instead of registering another one', async () => {
    sessionStorage.setItem(key, JSON.stringify({ token: 'existing-fixture', expiresAt: Date.now() + 60000 }))
    const fetch = server(() => response(profile, 200))
    mount()
    await screen.findByRole('heading', { name: 'A minha conta' })
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/v1/auth/me'])
  })
})
