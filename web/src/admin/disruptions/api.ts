// Structural match for the shared admin transport, so the slice also builds before the shell lands.
export type AdminRequest = <T>(path: string, options?: {
  method?: string
  body?: unknown
  signal?: AbortSignal
  headers?: Readonly<Record<string, string>>
}) => Promise<T>

export const DISRUPTIONS_PATH = '/admin/disruptions'
const collection = '/api/v1/admin/disruptions'

export const kinds = ['delay', 'cancellation', 'diversion', 'other'] as const
export const statuses = ['active', 'closed', 'dismissed'] as const
export const scopeKinds = ['line', 'stop', 'trip'] as const
export const origins = ['automatic', 'operator'] as const
export const sources = ['telemetry', 'operator'] as const

export interface Scope {
  kind: typeof scopeKinds[number]
  id: string
}

export interface DisruptionInput {
  kind: typeof kinds[number]
  scopes: Scope[]
  description: string
  starts_at: string
  ends_at: string | null
}

export interface StaffDisruption extends DisruptionInput {
  id: string
  status: typeof statuses[number]
  origin: typeof origins[number]
  source: typeof sources[number]
  starts_local: string
  ends_local: string | null
  dated_trip_id: string | null
  version: number
  operator_controlled: boolean
  delay_seconds: number | null
  close_pending_since: string | null
  close_cause: string | null
  replaced_by: string | null
  created_at: string
  updated_at: string
}

export interface StaffDetail extends StaffDisruption {
  history: {
    occurred_at: string
    cause: string
    actor_id: string | null
    before: unknown
    after: unknown
    published: boolean
  }[]
}

export interface StaffList {
  items: StaffDisruption[]
  next_cursor: string | null
  processing: {
    may_be_out_of_date: boolean
    last_pass_at: string | null
    last_entry_at: string | null
    oldest_pending_at: string | null
  }
}

export type VersionedIntent =
  | { action: 'edit'; input: DisruptionInput; reactivate: boolean }
  | { action: 'close' | 'dismiss' }

export interface DisruptionFailure {
  status?: number
  code?: string
  message: string
  current?: StaffDisruption
  newerId?: string
}

export function failure(cause: unknown): DisruptionFailure {
  const error = cause as {
    status?: number
    code?: string
    body?: { error?: string; message?: string; current?: StaffDisruption; newer_id?: string }
  } | null
  return {
    status: error?.status,
    code: error?.code ?? error?.body?.error,
    message: error?.body?.message ?? 'The request could not be completed. Check your connection and try again.',
    current: error?.body?.current,
    newerId: error?.body?.newer_id,
  }
}

export const permissionDenied = ({ status }: DisruptionFailure) => status === 401 || status === 403
export const outcomeUnknown = ({ status }: DisruptionFailure) => !status || status >= 500 || status === 408

function itemPath(id: string) {
  return `${collection}/${encodeURIComponent(id)}`
}

export function disruptionLink(id?: string) {
  return id === undefined ? DISRUPTIONS_PATH : `${DISRUPTIONS_PATH}?${new URLSearchParams({ id })}`
}

export const readList = (request: AdminRequest, query: string, signal: AbortSignal) =>
  request<StaffList>(query ? `${collection}?${query}` : collection, { signal })

export const readDetail = (request: AdminRequest, id: string, signal: AbortSignal) =>
  request<StaffDetail>(itemPath(id), { signal })

export function createDisruption(request: AdminRequest, frozen: { key: string; input: DisruptionInput }, signal: AbortSignal) {
  return request<StaffDisruption>(collection, {
    method: 'POST',
    body: frozen.input,
    signal,
    headers: { 'Idempotency-Key': frozen.key },
  })
}

export function changeDisruption(request: AdminRequest, detail: StaffDetail, intent: VersionedIntent, signal: AbortSignal) {
  const version = { expected_version: detail.version }
  if (intent.action === 'edit') {
    return request<StaffDisruption>(itemPath(detail.id), {
      method: 'PUT',
      body: { ...intent.input, ...version, ...(intent.reactivate ? { status: 'active' } : {}) },
      signal,
    })
  }
  return request<StaffDisruption>(`${itemPath(detail.id)}/${intent.action}`, {
    method: 'POST', body: version, signal,
  })
}

// Keep explicit offsets and sub-millisecond precision across a read/edit round trip.
export function instantMicros(value: string) {
  const match = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2}:\d{2})(?:\.(\d{1,9}))?(Z|[+-]\d{2}:\d{2})$/i.exec(value)
  if (!match) return null
  const [, date, time, fraction = '', offset] = match
  const wallTime = new Date(`${date}T${time}Z`)
  const milliseconds = Date.parse(`${date}T${time}${offset}`)
  if (!Number.isFinite(milliseconds) || !Number.isFinite(wallTime.getTime())
    || wallTime.toISOString().slice(0, 19) !== `${date}T${time}`) return null
  return BigInt(milliseconds) * 1000n + BigInt(fraction.padEnd(6, '0').slice(0, 6))
}

// 005's Lisbon display projection drops fractions. The UTC field retains them.
export function editInstant(utc: string, local: string) {
  const fraction = /\.\d+(?=Z$)/.exec(utc)?.[0]
  return fraction ? local.replace(/(Z|[+-]\d{2}:\d{2})$/, `${fraction}$1`) : local
}

const lisbonTime = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Europe/Lisbon', dateStyle: 'medium', timeStyle: 'long',
})

export function displayTime(utc: string) {
  return lisbonTime.format(new Date(utc))
}

export function reflectsIntent(detail: StaffDetail, intent: VersionedIntent) {
  if (intent.action !== 'edit') {
    return detail.status === (intent.action === 'close' ? 'closed' : 'dismissed')
  }
  const { input, reactivate } = intent
  return (!reactivate || detail.status === 'active')
    && detail.kind === input.kind
    && detail.description === input.description
    && instantMicros(detail.starts_at) === instantMicros(input.starts_at)
    && (detail.ends_at === null || input.ends_at === null
      ? detail.ends_at === input.ends_at
      : instantMicros(detail.ends_at) === instantMicros(input.ends_at))
    && detail.scopes.length === input.scopes.length
    && input.scopes.every((scope) => detail.scopes.some(({ kind, id }) => kind === scope.kind && id === scope.id))
}
