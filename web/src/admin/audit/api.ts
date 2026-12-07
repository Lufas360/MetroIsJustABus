import type { AdminRequest } from '../api'

export const eventKinds = [
  'sign_in', 'sign_in_failed', 'sign_in_throttled', 'password_changed',
  'account_created', 'account_disabled', 'staff_password_set', 'device_registered',
  'device_disabled', 'device_key_issued', 'device_key_revoked', 'disruption_created',
  'disruption_edited', 'disruption_closed', 'disruption_dismissed', 'network_item_created',
  'network_item_edited', 'network_item_retired', 'bus_capacity_changed',
  'ticket_type_created', 'ticket_type_edited', 'ticket_voided',
] as const

export interface AuditFilters {
  actor: string
  subject: string
  kind: typeof eventKinds[number] | ''
  from: string
  to: string
}

interface AuditSubject {
  kind: string
  id: string
  label?: string
}

export interface AuditEntry {
  id: number
  occurred_at: string
  occurred_at_local: string
  kind: typeof eventKinds[number]
  actor: {
    kind: string
    id?: string
    label?: string
    role?: 'passenger' | 'operator' | 'admin'
  }
  subject?: AuditSubject
  before?: unknown
  after?: unknown
  address?: string
}

export interface AuditResponse {
  items: AuditEntry[]
  next_cursor?: string
}

export function readAudit(request: AdminRequest, filters: AuditFilters, cursor: string | undefined, signal: AbortSignal) {
  const params = new URLSearchParams()
  for (const [field, value] of Object.entries(filters)) {
    if (value !== '') params.set(field, value)
  }
  if (cursor !== undefined) params.set('cursor', cursor)
  return request<AuditResponse>(`/api/v1/admin/audit${params.size ? `?${params}` : ''}`, { signal })
}
