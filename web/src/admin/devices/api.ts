import { AdminApiError, type AdminRequest } from '../api'

interface DeviceKey { key_id: string; key_hint: string; created_at: string; revoked_at: string | null }
export interface Device {
  id: string
  name: string
  device_type: 'bus' | 'validator'
  disabled: boolean
  keys: DeviceKey[]
  bus_id?: string
  /** Buses only: the values in effect (012). */
  capacity?: number
  seated?: number
}
interface IssuedKey { key_id: string; key: string; key_hint: string }
export interface IssuedDeviceKey extends IssuedKey { device: string }

const devicePath = (id: string) => `/api/v1/admin/devices/${encodeURIComponent(id)}`

export const devices = (request: AdminRequest, signal: AbortSignal) =>
  request<Device[]>('/api/v1/admin/devices', { signal })
export const register = (request: AdminRequest, body: Pick<Device, 'id' | 'name' | 'device_type' | 'bus_id'>, signal: AbortSignal) =>
  request<Device>('/api/v1/admin/devices', { method: 'POST', body, signal })
export const disable = (request: AdminRequest, id: string, signal: AbortSignal) =>
  request<void>(`${devicePath(id)}/disable`, { method: 'POST', body: {}, signal })
export const issue = (request: AdminRequest, id: string, signal: AbortSignal) =>
  request<IssuedKey>(`${devicePath(id)}/keys`, { method: 'POST', body: {}, signal })
export const revoke = (request: AdminRequest, key: string, signal: AbortSignal) =>
  request<void>(`/api/v1/admin/device-keys/${encodeURIComponent(key)}/revoke`, { method: 'POST', body: {}, signal })

export const setCapacity = (request: AdminRequest, id: string, body: { capacity: number; seated: number }, signal: AbortSignal) =>
  request<unknown>(`${devicePath(id)}/capacity`, { method: 'PUT', body, signal })

export function localTime(value: string): string {
  return new Intl.DateTimeFormat('pt-PT', {
    dateStyle: 'short', timeStyle: 'short', timeZone: 'Europe/Lisbon',
  }).format(new Date(value))
}

export function deviceError(error: unknown, mutation: boolean): string {
  if (error instanceof AdminApiError) {
    if (error.status === 401) return 'Sessão inválida ou expirada. Entre novamente.'
    if (error.status === 403) return 'A sua conta não tem permissão para esta ação.'
    if (error.status === 409) return 'Já existe um dispositivo com esse identificador.'
    if (error.status === 422) return 'Verifique os dados introduzidos.'
  }
  return mutation
    ? 'Não foi possível confirmar o resultado. Atualize a lista antes de repetir a ação.'
    : 'Não foi possível carregar a lista. Tente atualizar.'
}
