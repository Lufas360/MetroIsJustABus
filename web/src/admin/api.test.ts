// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'
import { createAdminRequest, login } from './api'
import * as devices from './devices/api'

afterEach(() => vi.unstubAllGlobals())

const session = {
  token: 'test-bearer',
  expiresAt: Date.now() + 3600000,
}

it('verifies the actual account and refuses a passenger role', async () => {
  const fetch = vi.fn()
    .mockResolvedValueOnce(Response.json({ access_token: session.token, expires_in: 3600 }))
    .mockResolvedValueOnce(Response.json({ id: 'account', email: 'fixture@example.test', role: 'passenger' }))
  vi.stubGlobal('fetch', fetch)
  await expect(login('fixture@example.test', 'fixture-password')).rejects.toMatchObject({ status: 403 })
  expect(fetch.mock.calls[1][0]).toBe('/api/v1/auth/me')
  expect(fetch.mock.calls[1][1].headers.get('Authorization')).toBe('Bearer test-bearer')
  expect(fetch.mock.calls[1][1].body).toBeUndefined()
})

it('sends same-origin bearer, JSON, abort signal and allowlisted idempotency header', async () => {
  const controller = new AbortController()
  const fetch = vi.fn().mockResolvedValue(new Response(null, { status: 204 }))
  vi.stubGlobal('fetch', fetch)
  const request = createAdminRequest(session)
  await expect(request('/api/v1/admin/example', {
    method: 'POST', body: { version: 1 }, signal: controller.signal,
    headers: { 'idempotency-key': 'fixed-uuid', Authorization: 'ignore', 'X-Device-Key': 'ignore' },
  })).resolves.toBeUndefined()
  const [path, init] = fetch.mock.calls[0]
  expect(path).toBe('/api/v1/admin/example')
  expect(init).toMatchObject({ method: 'POST', body: '{"version":1}', cache: 'no-store', redirect: 'error' })
  expect(Object.fromEntries(init.headers)).toEqual({ accept: 'application/json', authorization: 'Bearer test-bearer',
    'content-type': 'application/json', 'idempotency-key': 'fixed-uuid' })
  controller.abort()
  expect(init.signal.aborted).toBe(true)
  await expect(request('/api/v1/../../different')).rejects.toThrow('same-origin')
  await expect(request('//other.test/api/v1/admin/example')).rejects.toThrow('same-origin')
  expect(fetch).toHaveBeenCalledTimes(1)
})

it('preserves structured HTTP errors and discards late results after session end', async () => {
  let resolveResponse!: (response: Response) => void
  const response = new Promise<Response>(resolve => { resolveResponse = resolve })
  const fetch = vi.fn()
    .mockResolvedValueOnce(Response.json({ error: 'conflict', current: { version: 2 } }, { status: 409 }))
    .mockReturnValueOnce(response)
  vi.stubGlobal('fetch', fetch)
  const controller = new AbortController()
  const request = createAdminRequest(session, controller.signal)
  await expect(request('/api/v1/admin/example')).rejects.toMatchObject({
    status: 409, code: 'conflict', body: { current: { version: 2 } }, detail: { current: { version: 2 } },
  })
  const pending = request('/api/v1/admin/example')
  controller.abort()
  resolveResponse(Response.json({ items: [] }))
  await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
})

it('uses the 002/007 device routes and handles empty revoke and disable responses', async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json({ id: 'validator-04' }))
    .mockResolvedValue(new Response(null, { status: 204 }))
  vi.stubGlobal('fetch', fetch)
  const request = createAdminRequest(session)
  const signal = new AbortController().signal
  await devices.register(request, { id: 'validator-04', name: 'Validator 04', device_type: 'validator', bus_id: 'bus-04' }, signal)
  expect(JSON.parse(fetch.mock.calls[0][1].body)).toEqual({
    id: 'validator-04', name: 'Validator 04', device_type: 'validator', bus_id: 'bus-04',
  })
  await expect(devices.revoke(request, 'key-id', signal)).resolves.toBeUndefined()
  await expect(devices.disable(request, 'bus-04', signal)).resolves.toBeUndefined()
  expect(fetch.mock.calls[1][0]).toBe('/api/v1/admin/device-keys/key-id/revoke')
  expect(fetch.mock.calls[2][0]).toBe('/api/v1/admin/devices/bus-04/disable')
})

it('keeps device times in Europe/Lisbon', () => {
  expect(devices.localTime('2026-07-01T23:30:00Z')).toContain('02/07')
  expect(devices.localTime('2026-07-01T23:30:00Z')).toContain('00:30')
  expect(devices.localTime('2026-10-25T00:30:00Z')).toBe(devices.localTime('2026-10-25T01:30:00Z'))
})
