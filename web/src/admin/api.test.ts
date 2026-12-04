import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApiRequestError } from '../api/client'
import * as admin from './api'

afterEach(() => vi.unstubAllGlobals())
function response(value: unknown, status = 200) { return new Response(status === 204 ? null : JSON.stringify(value), { status, headers: { 'Content-Type': 'application/json' } }) }

describe('admin uses the 002 access and device contracts', () => {
  it('checks the server account role before granting operator access', async () => {
    const fetch = vi.fn().mockResolvedValueOnce(response({ access_token: 'session' })).mockResolvedValueOnce(response({ id: 'id', email: 'a@b.test', role: 'passenger' }))
    vi.stubGlobal('fetch', fetch)
    await expect(admin.login('a@b.test', 'password')).rejects.toMatchObject({ status: 403 })
    expect(fetch.mock.calls[1][0]).toBe('/api/v1/auth/me')
    expect(fetch.mock.calls[1][1].headers.Authorization).toBe('Bearer session')
  })
  it('accepts operator accounts from the server and sends credentials only to login', async () => {
    const fetch = vi.fn().mockResolvedValueOnce(response({ access_token: 'session' })).mockResolvedValueOnce(response({ id: 'id', email: 'op@b.test', role: 'operator' }))
    vi.stubGlobal('fetch', fetch)
    const session = await admin.login('op@b.test', 'password')
    expect(session.account.role).toBe('operator')
    expect(JSON.parse(fetch.mock.calls[0][1].body)).toEqual({ email: 'op@b.test', password: 'password' })
    expect(fetch.mock.calls[1][1].body).toBeUndefined()
  })
  it('uses the device registration shape and handles empty revoke/disable responses', async () => {
    const fetch = vi.fn().mockResolvedValueOnce(response({ id: 'bus-04' })).mockResolvedValueOnce(response(null, 204)).mockResolvedValueOnce(response(null, 204))
    vi.stubGlobal('fetch', fetch)
    await admin.register('token', 'bus-04', 'Bus 04', 'bus')
    expect(JSON.parse(fetch.mock.calls[0][1].body)).toEqual({ id: 'bus-04', name: 'Bus 04', device_type: 'bus' })
    await expect(admin.revoke('token', 'key-id')).resolves.toBeUndefined()
    await expect(admin.disable('token', 'bus-04')).resolves.toBeUndefined()
    expect(fetch.mock.calls[1][0]).toBe('/api/v1/admin/device-keys/key-id/revoke')
    expect(fetch.mock.calls[2][0]).toBe('/api/v1/admin/devices/bus-04/disable')
  })
  it('does not retry an uncertain mutation and gives actionable recovery guidance', async () => {
    const fetch = vi.fn().mockRejectedValue(new TypeError('offline'))
    vi.stubGlobal('fetch', fetch)
    await expect(admin.issue('token', 'bus-04')).rejects.toThrow('offline')
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(admin.errorMessage(new TypeError('offline'))).toContain('Atualize a lista')
    expect(admin.errorMessage(new ApiRequestError(401))).toContain('Entre novamente')
    expect(admin.errorMessage(new ApiRequestError(403))).toContain('permissão')
    expect(admin.errorMessage(new ApiRequestError(503))).toContain('indisponível')
  })
  it('shows Lisbon local time across summer midnight and the repeated DST hour', () => {
    expect(admin.localTime('2026-07-01T23:30:00Z')).toContain('02/07')
    expect(admin.localTime('2026-07-01T23:30:00Z')).toContain('00:30')
    expect(admin.localTime('2026-10-25T00:30:00Z')).toBe(admin.localTime('2026-10-25T01:30:00Z'))
  })
})
