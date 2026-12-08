export class TicketQrError extends Error {
  constructor(readonly kind: 'session' | 'unavailable' | 'retry') {
    super(kind)
  }
}

export async function loadTicketQr(ticketId: string, session: string, signal: AbortSignal): Promise<string> {
  const response = await fetch('/api/v1/tickets/' + encodeURIComponent(ticketId) + '/qr', {
    headers: { Authorization: 'Bearer ' + session },
    cache: 'no-store',
    signal,
  })
  if (response.status === 401) throw new TicketQrError('session')
  if (response.status === 403 || response.status === 404) throw new TicketQrError('unavailable')
  if (!response.ok) throw new TicketQrError('retry')

  const body: { ticket_id?: unknown; token?: unknown; issued_at?: unknown } | null = await response.json()
  if (body?.ticket_id !== ticketId || typeof body.issued_at !== 'string'
    || !Number.isFinite(Date.parse(body.issued_at)) || typeof body.token !== 'string'
    || !body.token.trim() || new TextEncoder().encode(body.token).length > 256) {
    throw new TicketQrError('retry')
  }
  return body.token
}
