// FR-24/25/28: request and answers of POST /api/v1/validations
// (specs/007-qr-validation/contracts/validation-api.md).
export type RejectionReason = 'expired' | 'used' | 'invalid' | 'unknown'

export interface Accepted {
  result: 'accepted'
  kind: 'first' | 'transfer' | 'rescan'
  validated_at: string
  valid_until: string
  bus_id: string
}
export interface Rejected { result: 'rejected'; reason: RejectionReason }
export type Decision = Accepted | Rejected

/** What one request established. Only `decided` says anything about the ticket. */
export type Answer =
  | { kind: 'decided'; decision: Decision }
  /** No decision was received: the same key and token must be sent again (FR-25). */
  | { kind: 'unreachable' }
  | { kind: 'bad_key' }
  | { kind: 'not_linked' }
  /** The server refused the request itself; repeating it cannot help. */
  | { kind: 'refused' }

const TIMEOUT_MS = 5_000

function isDecision(body: unknown): body is Decision {
  const value = (body ?? {}) as Record<string, unknown>
  return value.result === 'accepted'
    ? typeof value.valid_until === 'string' && typeof value.bus_id === 'string'
    : value.result === 'rejected' && typeof value.reason === 'string'
}

export async function validate(
  deviceKey: string, token: string, idempotencyKey: string, signal: AbortSignal,
): Promise<Answer> {
  let response: Response
  let body: unknown
  try {
    response = await fetch('/api/v1/validations', {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
        'X-Device-Key': deviceKey,
        'Idempotency-Key': idempotencyKey,
      },
      body: JSON.stringify({ token }),
      signal: AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]),
      cache: 'no-store',
      redirect: 'error',
    })
    body = await response.json().catch(error => {
      // A body cut off by the network is an unknown outcome, not an empty answer.
      if (response.ok) throw error
      return undefined
    })
  } catch {
    return { kind: 'unreachable' }
  }
  if (response.ok) return isDecision(body) ? { kind: 'decided', decision: body } : { kind: 'unreachable' }
  if (response.status === 401) return { kind: 'bad_key' }
  if (response.status === 403) {
    return (body as { error?: string } | undefined)?.error === 'validator_not_linked'
      ? { kind: 'not_linked' } : { kind: 'bad_key' }
  }
  if (response.status === 408 || response.status === 429 || response.status >= 500) return { kind: 'unreachable' }
  return { kind: 'refused' }
}

/** A v4 UUID. `crypto.randomUUID` exists only on HTTPS and localhost; manual entry works without. */
export function newKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16))
  bytes[6] = (bytes[6] & 0x0f) | 0x40
  bytes[8] = (bytes[8] & 0x3f) | 0x80
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5')
}
