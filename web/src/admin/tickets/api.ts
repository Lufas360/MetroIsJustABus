import { AdminApiError, type AdminRequest } from '../api'

// Shapes of specs/010f-admin-tickets/contracts/http-api.md (FR-38).
export type TicketKind = 'single_ride' | 'pass_days' | 'pass_monthly'
export interface TicketType {
  id: string
  name: string
  price_cents: number
  currency: string
  kind: TicketKind
  period_days: number | null
  active: boolean
}
export interface Ticket {
  ticket_id: string
  order_id: string
  account_id: string
  ticket_type_id: string
  issued_at: string
  valid_until: string | null
  first_validated_at: string | null
  voided_at: string | null
  renewing: boolean
}
export interface TicketList { items: Ticket[]; more: boolean }

export const TYPES = '/api/v1/admin/ticket-types'

export const createType = (request: AdminRequest, body: Pick<TicketType, 'id' | 'name' | 'price_cents' | 'kind'> & { period_days?: number }) =>
  request<TicketType>(TYPES, { method: 'POST', body })
export const editType = (request: AdminRequest, id: string, body: Pick<TicketType, 'name' | 'price_cents' | 'active'>) =>
  request<TicketType>(`${TYPES}/${encodeURIComponent(id)}`, { method: 'PUT', body })
export const search = (request: AdminRequest, body: { ticket_id: string } | { email: string }, signal: AbortSignal) =>
  request<TicketList>('/api/v1/admin/tickets/search', { method: 'POST', body, signal })
export const voidTicket = (request: AdminRequest, id: string) =>
  request<Ticket>(`/api/v1/admin/tickets/${encodeURIComponent(id)}/void`, { method: 'POST' })

/** Cents of an amount typed as `1,50`, `1.5` or `2`; `null` when it is not one. */
export function parseEuros(text: string): number | null {
  const match = /^(\d{1,7})(?:[.,](\d{1,2}))?$/.exec(text.trim())
  if (!match) return null
  const cents = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'))
  return cents > 0 ? cents : null
}

export const eurosInput = (cents: number) => `${Math.floor(cents / 100)},${String(cents % 100).padStart(2, '0')}`

/** Every change here can be repeated safely, so an unknown outcome is answered by trying again. */
export function changeError(error: unknown): string {
  if (error instanceof AdminApiError) {
    if (error.status === 401 || error.status === 403) return 'A sua conta não tem permissão para esta ação.'
    if (error.status === 404) return 'Já não existe. Atualize a lista.'
    if (error.status === 409) return 'Já existe um tipo de bilhete com esse identificador.'
    if (error.status === 422) return 'Verifique os dados introduzidos.'
  }
  return 'Não foi possível confirmar o resultado. Pode repetir a ação sem a duplicar.'
}
