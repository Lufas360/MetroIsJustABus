
import { ApiRequestError } from './client'

export interface ValidationItem {
  id: number
  occurred_at_local: string
  kind: 'first' | 'transfer' | 'rescan' | 'rejected'
  outcome: 'accepted' | 'rejected'
  reason?: string
  bus_id: string
}

export interface ValidationPage {
  items: ValidationItem[]
  next_cursor?: string | null
}

export async function loadTicketValidations(id: string, token: string, signal: AbortSignal, cursor?: string): Promise<ValidationPage> {
  const query = cursor ? '?' + new URLSearchParams({ cursor }) : ''
  const response = await fetch('/api/v1/tickets/' + encodeURIComponent(id) + '/validations' + query, {
    headers: { Authorization: 'Bearer ' + token }, cache: 'no-store', signal,
  })
  if (!response.ok) throw new ApiRequestError(response.status)
  return response.json()
}
