// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import ValidatorPage, { RESULT_MS, RETRY_MS, SAME_CODE_MS } from './ValidatorPage'
import * as camera from './camera'
import { MemoryRouter } from 'react-router-dom'
import App from '../App'

const accepted = { result: 'accepted', kind: 'first', validation_id: 1, ticket_id: 't',
  validated_at: '2026-12-07T10:02:11Z', valid_until: '2026-12-07T11:02:11Z', bus_id: 'bus-01' }
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status })

const fetcher = vi.fn<(url: string, init: RequestInit) => Promise<Response>>()
let see: (code: string) => void
let cameraResult: (failure: camera.CameraFailure) => void

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('fetch', fetcher)
  vi.spyOn(camera, 'scan').mockImplementation((_video, onCode) => {
    see = code => act(() => onCode(code))
    return new Promise(resolve => { cameraResult = resolve })
  })
  sessionStorage.setItem('validator.device-key', 'mk_device')
})
afterEach(() => {
  cleanup()
  sessionStorage.clear()
  fetcher.mockReset()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const flush = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms))
const header = (call: number, name: string) => new Headers(fetcher.mock.calls[call][1].headers).get(name)

it('asks for the device key, keeps it for the tab and sends it with the scanned token', async () => {
  sessionStorage.clear()
  render(<ValidatorPage />)
  fireEvent.change(screen.getByLabelText('Chave do dispositivo'), { target: { value: ' mk_new ' } })
  fireEvent.click(screen.getByText('Guardar chave'))
  expect(sessionStorage.getItem('validator.device-key')).toBe('mk_new')

  fetcher.mockResolvedValueOnce(json(200, accepted))
  see('v1.token')
  await flush()
  expect(fetcher.mock.calls[0][0]).toBe('/api/v1/validations')
  expect(header(0, 'X-Device-Key')).toBe('mk_new')
  expect(header(0, 'Idempotency-Key')).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
  expect(JSON.parse(fetcher.mock.calls[0][1].body as string)).toEqual({ token: 'v1.token' })
  expect(screen.getByRole('heading', { name: 'Aceite' })).toBeTruthy()
  expect(screen.getByText(/11:02/)).toBeTruthy()
})

it.each([
  ['expired', 'O bilhete expirou.'],
  ['used', 'O bilhete já não pode ser usado.'],
  ['invalid', 'O código não é um bilhete válido.'],
  ['unknown', 'O bilhete não existe.'],
])('shows the reason of a rejection: %s', async (reason, text) => {
  render(<ValidatorPage />)
  fetcher.mockResolvedValueOnce(json(200, { result: 'rejected', reason }))
  see('v1.token')
  await flush()
  expect(screen.getByRole('heading', { name: 'Recusado' })).toBeTruthy()
  expect(screen.getByText(text)).toBeTruthy()
})

it('says it cannot validate during an outage and retries with the same key until decided', async () => {
  render(<ValidatorPage />)
  fetcher.mockRejectedValueOnce(new TypeError('network'))
    .mockResolvedValueOnce(json(503, { error: 'database_unavailable' }))
    .mockResolvedValueOnce(new Response('{"result":"acc', { status: 200 }))
    .mockResolvedValueOnce(json(200, accepted))
  see('v1.token')
  await flush()
  for (let retry = 1; retry <= 3; retry++) {
    expect(screen.getByRole('heading', { name: 'Não é possível validar' })).toBeTruthy()
    expect(screen.queryByText('Recusado')).toBeNull()
    see('v1.other') // a second ticket does not replace the undecided one
    await flush(RETRY_MS)
    expect(fetcher).toHaveBeenCalledTimes(retry + 1)
  }
  expect(screen.getByRole('heading', { name: 'Aceite' })).toBeTruthy()
  const keys = fetcher.mock.calls.map((_, call) => header(call, 'Idempotency-Key'))
  expect(new Set(keys).size).toBe(1)
  expect(new Set(fetcher.mock.calls.map(call => call[1].body)).size).toBe(1)
})

it('sends one request at a time when a retry is asked for while one is in flight', async () => {
  render(<ValidatorPage />)
  fetcher.mockRejectedValueOnce(new TypeError('network')).mockReturnValueOnce(new Promise(() => {}))
  see('v1.token')
  await flush()
  await flush(RETRY_MS)
  expect(fetcher).toHaveBeenCalledTimes(2)
  fireEvent.click(screen.getByText('Tentar já'))
  await flush()
  expect(fetcher).toHaveBeenCalledTimes(2)
})

it('abandons an undecided ticket without retrying it and gives the next one a new key', async () => {
  render(<ValidatorPage />)
  fetcher.mockRejectedValueOnce(new TypeError('network')).mockResolvedValueOnce(json(200, accepted))
  see('v1.token')
  await flush()
  fireEvent.click(screen.getByText('Desistir deste bilhete'))
  await flush(RETRY_MS * 2)
  expect(fetcher).toHaveBeenCalledTimes(1)
  see('v1.other')
  await flush()
  expect(header(1, 'Idempotency-Key')).not.toBe(header(0, 'Idempotency-Key'))
})

it('validates a code left in front of the camera once, and again after it was taken away', async () => {
  render(<ValidatorPage />)
  fetcher.mockImplementation(() => Promise.resolve(json(200, accepted)))
  see('v1.token')
  for (let shown = 0; shown < RESULT_MS * 2; shown += 500) {
    await flush(500)
    see('v1.token')
  }
  expect(fetcher).toHaveBeenCalledTimes(1)
  expect(screen.getByText(/Aponte a câmara/)).toBeTruthy()
  await flush(SAME_CODE_MS)
  see('v1.token')
  await flush()
  expect(fetcher).toHaveBeenCalledTimes(2)
})

it.each([[401, 'unauthenticated'], [403, 'forbidden']])('forgets a key the server refuses with %i', async (status, error) => {
  render(<ValidatorPage />)
  fetcher.mockResolvedValueOnce(json(status, { error }))
  see('v1.token')
  await flush()
  expect(screen.getByRole('alert').textContent).toContain('A chave foi recusada')
  expect(sessionStorage.getItem('validator.device-key')).toBeNull()
})

it('keeps the key of a validator without a bus and says what is missing', async () => {
  render(<ValidatorPage />)
  fetcher.mockResolvedValueOnce(json(403, { error: 'validator_not_linked' }))
  see('v1.token')
  await flush()
  expect(screen.getByText(/não está associado a um autocarro/)).toBeTruthy()
  expect(sessionStorage.getItem('validator.device-key')).toBe('mk_device')
})

it('still validates by manual entry when the camera is refused', async () => {
  render(<ValidatorPage />)
  await act(async () => cameraResult('denied'))
  expect(screen.getByRole('alert').textContent).toContain('O acesso à câmara foi recusado')
  fetcher.mockResolvedValueOnce(json(200, accepted))
  fireEvent.change(screen.getByLabelText('Código do bilhete'), { target: { value: 'v1.typed' } })
  fireEvent.click(screen.getByText('Validar'))
  await flush()
  expect(JSON.parse(fetcher.mock.calls[0][1].body as string)).toEqual({ token: 'v1.typed' })
  expect(screen.getByRole('heading', { name: 'Aceite' })).toBeTruthy()
})

it('opens the direct device route without staff and never accepts an invalid credential', async () => {
  sessionStorage.clear()
  render(<MemoryRouter initialEntries={['/validator']}><App /></MemoryRouter>)
  expect(screen.getByRole('heading', { name: 'Configurar validador' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Validar' })).toBeNull()
  expect(fetcher).not.toHaveBeenCalled()

  fetcher.mockResolvedValueOnce(json(401, { error: 'unauthenticated' }))
  fireEvent.change(screen.getByLabelText('Chave do dispositivo'), { target: { value: 'invalid-fixture-key' } })
  fireEvent.click(screen.getByRole('button', { name: 'Guardar chave' }))
  see('fixture-ticket')
  await flush()
  expect(fetcher.mock.calls[0][0]).toBe('/api/v1/validations')
  expect(header(0, 'Authorization')).toBeNull()
  expect(screen.getByRole('alert').textContent).toContain('A chave foi recusada')
  expect(screen.queryByRole('heading', { name: 'Aceite' })).toBeNull()
})
