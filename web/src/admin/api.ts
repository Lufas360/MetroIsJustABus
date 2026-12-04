// FR-40/43: the server is authoritative; sessions and issued keys stay in memory.
import { ApiRequestError } from '../api/client'

export interface Account { id: string; email: string; role: 'passenger' | 'operator' | 'admin' }
export interface Session { token: string; account: Account }
export interface DeviceKey { key_id: string; key_hint: string; created_at: string; revoked_at: string | null }
export interface Device { id: string; name: string; device_type: 'bus' | 'validator'; disabled: boolean; keys: DeviceKey[] }
export interface IssuedKey { key_id: string; key: string; key_hint: string }

export async function request<T>(path: string, token?: string, method = 'GET', body?: unknown): Promise<T> {
  const response = await fetch(`/api/v1${path}`, {
    method,
    headers: { Accept: 'application/json', ...(body === undefined ? {} : { 'Content-Type': 'application/json' }), ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    cache: 'no-store',
  })
  if (!response.ok) throw new ApiRequestError(response.status, await response.json().catch(() => undefined))
  if (response.status === 204) return undefined as T
  return await response.json() as T
}

export async function login(email: string, password: string): Promise<Session> {
  const auth = await request<{ access_token: string }>('/auth/login', undefined, 'POST', { email, password })
  const account = await request<Account>('/auth/me', auth.access_token)
  if (account.role !== 'admin' && account.role !== 'operator') throw new ApiRequestError(403, { error: 'forbidden', message: 'Esta conta não tem acesso à operação.' })
  return { token: auth.access_token, account }
}
export const devices = (token: string) => request<Device[]>('/admin/devices', token)
export const register = (token: string, id: string, name: string, device_type: Device['device_type']) => request<Device>('/admin/devices', token, 'POST', { id, name, device_type })
export const disable = (token: string, id: string) => request<void>(`/admin/devices/${encodeURIComponent(id)}/disable`, token, 'POST', {})
export const issue = (token: string, id: string) => request<IssuedKey>(`/admin/devices/${encodeURIComponent(id)}/keys`, token, 'POST', {})
export const revoke = (token: string, key: string) => request<void>(`/admin/device-keys/${encodeURIComponent(key)}/revoke`, token, 'POST', {})
export function localTime(value: string): string {
  return new Intl.DateTimeFormat('pt-PT', { dateStyle: 'short', timeStyle: 'short', timeZone: 'Europe/Lisbon' }).format(new Date(value))
}
export function errorMessage(error: unknown): string {
  if (error instanceof ApiRequestError) {
    if (error.status === 401) return 'Sessão inválida ou expirada. Entre novamente.'
    if (error.status === 403) return 'A sua conta não tem permissão para esta ação.'
    if (error.status === 503) return 'Serviço temporariamente indisponível. Atualize antes de repetir uma alteração.'
    if (error.status === 409) return 'Já existe um dispositivo com esse identificador.'
    if (error.status === 422) return 'Verifique os dados introduzidos.'
    return 'Não foi possível concluir a operação.'
  }
  return 'Não foi possível confirmar o resultado. Atualize a lista antes de repetir a ação.'
}
