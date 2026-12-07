/** HTTP v1 contracts for FR-36. This structural seam matches the shell's AdminRequest export. */
export type AdminRequest = <T>(path: string, options?: {
  method?: string
  body?: unknown
  signal?: AbortSignal
  headers?: Readonly<Record<string, string>>
}) => Promise<T>

export const kinds = ['lines', 'stops', 'variants', 'timetables', 'trips'] as const
export type Kind = typeof kinds[number]
export const labels: Record<Kind, string> = {
  lines: 'Lines', stops: 'Stops', variants: 'Variants', timetables: 'Timetables', trips: 'Trips',
}
export const singular: Record<Kind, string> = {
  lines: 'line', stops: 'stop', variants: 'variant', timetables: 'timetable', trips: 'trip',
}
export const dayTypes = ['working_day', 'saturday', 'sunday_holiday'] as const
export const dayLabels = { working_day: 'Working day', saturday: 'Saturday', sunday_holiday: 'Sunday / holiday' }
type DayType = typeof dayTypes[number]
export const timetableKinds = ['official', 'derived'] as const
type TimetableKind = typeof timetableKinds[number]
type Direction = 'outbound' | 'inbound'

export type Filters = {
  q: string
  status: 'all' | 'in_service' | 'retired'
  timetable_kind: '' | TimetableKind
  day_type: '' | DayType
}
export const emptyFilters: Filters = { q: '', status: 'all', timetable_kind: '', day_type: '' }
export const hasScheduleFilters = (kind: Kind) => kind === 'timetables' || kind === 'trips'

type SummaryFields = { id: string; origin: 'staff' | 'snapshot'; in_service: boolean }
type LineContext = { line_id: string; line_code: string; line_name: string }
type ScheduleContext = LineContext & { timetable_kind: TimetableKind; day_type: DayType }
type Summaries = {
  lines: { name: string; code: string }
  stops: { name: string }
  variants: LineContext & { direction: Direction }
  timetables: ScheduleContext & { valid_from: string }
  trips: ScheduleContext & { timetable_id: string; variant_id: string }
}
type Summary = { [K in Kind]: SummaryFields & Summaries[K] }[Kind]
export type Page = { items: Summary[]; next_cursor: string | null }

export type Coordinates = { lat: number; lon: number }
export type VariantStop = Coordinates & { stop_id: string }
export type ShapePoint = [number, number]
export type StopTime = { position: number; departure_local_time: string; arrival_local_time: string | null }

export type Values = {
  lines: { code: string; name: string; color: string }
  stops: Coordinates & { name: string }
  variants: { line_id: string; direction: Direction; stops: VariantStop[]; shape: ShapePoint[] }
  timetables: { line_id: string; day_type: DayType; kind: TimetableKind; valid_from: string }
  trips: { timetable_id: string; variant_id: string; stop_times: StopTime[] }
}

export type Ref = { kind: Kind; id: string }
export type Draft = { [K in Kind]: { kind: K; values: Values[K] } }[Kind]
export type Detail = Draft & SummaryFields & { version: number }
type WireDetail = SummaryFields & { version: number } & Values[Kind]
export type Intent =
  | { action: 'create'; id: string; draft: Draft }
  | { action: 'edit'; id: string; version: number; draft: Draft }
  | { action: 'retire'; id: string; version: number; kind: Kind }

type Problem = { failed: string; why: string; how_to_fix: string }
type FailureBody = { message?: string; error?: string; problems?: Problem[]; used_by?: {kind: string; id: string}[] }

export function failure(cause: unknown) {
  const err = cause as { status?: number; code?: string; body?: FailureBody; message?: string } | null
  const body = err?.body
  const status = err?.status
  const code = err?.code ?? body?.error
  const dependencies = (body?.used_by ?? []).flatMap(({kind, id}) => {
    const collection = kinds.find((key) => singular[key] === kind)
    return collection ? [{kind: collection, id}] : []
  })
  let message = body?.message ?? (status ? err?.message : undefined)
  if (code === 'network_not_loaded') message = 'Network data has not been loaded yet.'
  if (code === 'database_unavailable') message = 'Network storage is temporarily unavailable.'
  return {
    status, code, dependencies, message: message ?? 'The request could not be completed.',
    problems: body?.problems ?? [],
  }
}
export type Failure = ReturnType<typeof failure>
export const accessLost = ({status}: Failure) => status === 401 || status === 403

const pathFor = ({kind, id}: Ref) => `/api/v1/admin/${kind}/${encodeURIComponent(id)}`

function detailFrom(kind: Kind, wire: WireDetail): Detail {
  const { id, origin, in_service, version, ...values } = wire
  const draft = {kind, values} as Draft // the path determines the 005 values shape
  return { ...draft, id, origin, in_service, version }
}

export function search(request: AdminRequest, kind: Kind, filters: Filters, cursor: string | null, signal: AbortSignal) {
  const params = new URLSearchParams()
  if (filters.q.trim()) params.set('q', filters.q.trim())
  if (filters.status !== 'all') params.set('status', filters.status)
  if (hasScheduleFilters(kind)) {
    if (filters.timetable_kind) params.set('timetable_kind', filters.timetable_kind)
    if (filters.day_type) params.set('day_type', filters.day_type)
  }
  if (cursor) params.set('cursor', cursor)
  return request<Page>(`/api/v1/admin/${kind}${params.size ? `?${params}` : ''}`, {signal})
}

export async function readDetail(request: AdminRequest, ref: Ref, signal: AbortSignal) {
  return detailFrom(ref.kind, await request<WireDetail>(pathFor(ref), {signal}))
}

export const intentRef = (intent: Intent): Ref => ({
  kind: intent.action === 'retire' ? intent.kind : intent.draft.kind,
  id: intent.id,
})

export async function mutate(request: AdminRequest, intent: Intent, signal: AbortSignal) {
  const ref = intentRef(intent)
  const detailPath = pathFor(ref)
  const version = intent.action === 'create' ? {} : {expected_version: intent.version}
  switch (intent.action) {
    case 'create':
      return detailFrom(ref.kind, await request<WireDetail>(`/api/v1/admin/${ref.kind}`, {
        method: 'POST', body: {id: intent.id, ...intent.draft.values}, signal,
      }))
    case 'edit':
      return detailFrom(ref.kind, await request<WireDetail>(detailPath, {
        method: 'PUT', body: {...intent.draft.values, ...version}, signal,
      }))
    case 'retire':
      return detailFrom(ref.kind, await request<WireDetail>(`${detailPath}/retire`, {
        method: 'POST', body: version, signal,
      }))
  }
}

function stable(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stable).join(',')}]`
  if (value !== null && typeof value === 'object') {
    return `{${Object.entries(value).sort(([a], [b]) => a.localeCompare(b))
      .map(([key, inner]) => `${JSON.stringify(key)}:${stable(inner)}`).join(',')}}`
  }
  return JSON.stringify(value)
}

/** Recovery compares only editable values, independent of JSON object key order. */
export function applied(intent: Intent, live: Detail) {
  if (intent.action === 'retire') return !live.in_service
  if (intent.action === 'create' && live.origin !== 'staff') return false
  return stable(live.values) === stable(intent.draft.values)
}

export function summaryName(item: Summary) {
  if ('code' in item) return `${item.code} · ${item.name}`
  if ('name' in item) return item.name
  const line = `${item.line_code} · ${item.line_name}`
  if ('direction' in item) return `${line} · ${item.direction}`
  const context = `${line} · ${item.timetable_kind} · ${dayLabels[item.day_type]}`
  if ('valid_from' in item) return `${context} · from ${item.valid_from}`
  return `${context} · ${item.variant_id} · ${item.timetable_id}`
}
