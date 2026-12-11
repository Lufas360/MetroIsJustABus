import { useCallback, useState, type FormEvent } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import {
  createDisruption, displayTime, disruptionLink, instantMicros, origins, outcomeUnknown, readList, scopeKinds, sources, statuses,
  type AdminRequest, type DisruptionFailure, type DisruptionInput, type StaffDisruption,
} from './api'
import { DisruptionDetail } from './DisruptionDetail'
import { DisruptionForm, initialDraft } from './DisruptionForm'
import { useRead, useWrite } from './requests'
import './disruptions.css'

export { DISRUPTIONS_PATH } from './api'

function ListFilters({ onApply }: { onApply: (query: string) => void }) {
  const [invalid, setInvalid] = useState('')
  function apply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const query = new URLSearchParams()
    for (const [field, raw] of new FormData(event.currentTarget).entries()) {
      const value = String(raw).trim()
      if (value) query.set(field, value)
    }
    if (query.has('scope_id') !== query.has('scope_kind')) {
      return setInvalid('Choose a scope type and enter its ID together.')
    }
    const from = query.get('from')
    const to = query.get('to')
    const start = from ? instantMicros(from) : null
    const end = to ? instantMicros(to) : null
    if ((from && start === null) || (to && end === null)) {
      return setInvalid('Enter filter times with an explicit UTC offset or Z.')
    }
    if (start !== null && end !== null && end < start) {
      return setInvalid('The end of the filter period must be at or after its start.')
    }
    setInvalid('')
    onApply(query.toString())
  }
  return (
    <form className="disruptions-form" onSubmit={apply}>
      <div className="disruptions-row">
        <label>Status <select name="status"><option value="">All</option>{statuses.map((x) => <option key={x}>{x}</option>)}</select></label>
        <label>Origin <select name="origin"><option value="">All</option>{origins.map((x) => <option key={x}>{x}</option>)}</select></label>
        <label>Source <select name="source"><option value="">All</option>{sources.map((x) => <option key={x}>{x}</option>)}</select></label>
        <label>Scope type <select name="scope_kind"><option value="">All</option>{scopeKinds.map((x) => <option key={x}>{x}</option>)}</select></label>
        <label>Scope ID <input name="scope_id" /></label>
      </div>
      <details>
        <summary>Period and page size</summary>
        <p>Enter timestamps with an offset for the date in Lisbon, such as 2026-07-01T10:00:00+01:00.</p>
        <div className="disruptions-row">
          <label>Overlaps from <input name="from" /></label>
          <label>Overlaps to <input name="to" /></label>
          <label>Page size <input name="limit" type="number" min={1} max={100} /></label>
        </div>
      </details>
      {invalid && <p role="alert">{invalid}</p>}
      <div className="disruptions-row">
        <button type="submit">Apply filters</button>
        <button type="reset" onClick={() => { setInvalid(''); onApply('') }}>Clear filters</button>
      </div>
    </form>
  )
}

interface CreateProps {
  request: AdminRequest
  deny: (error: DisruptionFailure) => void
  onCreated: (record: StaffDisruption) => void
  onCancel: () => void
  onReconcile: () => void
  listRefreshed: boolean
  onResolved: () => void
}

interface CreateAttempt {
  key: string
  input: DisruptionInput
}

function CreatePanel({ request, deny, onCreated, onCancel, onReconcile, listRefreshed, onResolved }: CreateProps) {
  const [draft, setDraft] = useState(initialDraft)
  const [attempt, setAttempt] = useState<CreateAttempt>()
  const [error, setError] = useState<DisruptionFailure>()
  const write = useWrite(deny)
  const keyConflict = error?.code === 'idempotency_conflict'
  function send(input: DisruptionInput, previous?: CreateAttempt) {
    void write.run((signal) => {
      const frozen = previous ?? { key: crypto.randomUUID(), input }
      setAttempt(frozen)
      setError(undefined)
      return createDisruption(request, frozen, signal)
    }, onCreated, (failure) => {
      setError(failure)
      if (!outcomeUnknown(failure) && failure.code !== 'idempotency_conflict') setAttempt(undefined)
    })
  }
  return (
    <section aria-label="Create disruption">
      <h3>Create disruption</h3>
      {error && <div role="alert">
        <p>{keyConflict
          ? 'This create key is already associated with a different request. Check the staff list and detail for an existing disruption before starting a new attempt.'
          : outcomeUnknown(error)
            ? 'The outcome of this creation is unknown. Retry the original request or check the staff list and detail for an existing disruption.'
            : error.message}</p>
      </div>}
      {attempt && !write.busy && <>
        <div className="disruptions-row">
          {!keyConflict && <button type="button" onClick={() => send(attempt.input, attempt)}>Retry original create</button>}
          <button type="button" onClick={onReconcile}>Refresh staff list for reconciliation</button>
        </div>
        {listRefreshed && <button type="button" onClick={() => {
          setAttempt(undefined)
          setError(undefined)
          onResolved()
        }}>I checked the list and detail. Unlock this draft.</button>}
      </>}
      <DisruptionForm request={request} deny={deny} draft={draft} onChange={setDraft}
        disabled={write.busy || !!attempt} submitLabel={write.busy ? 'Creating…' : 'Create disruption'}
        onSubmit={send} />
      <button type="button" disabled={write.busy || !!attempt} onClick={onCancel}>Cancel creation</button>
    </section>
  )
}

function Workspace({ request, deny }: { request: AdminRequest; deny: (error: DisruptionFailure) => void }) {
  const [params, setParams] = useSearchParams()
  const selected = params.get('id')
  const [query, setQuery] = useState('')
  const [cursors, setCursors] = useState<string[]>([])
  const [filterKey, setFilterKey] = useState(0)
  const [creating, setCreating] = useState(false)
  const [reconciling, setReconciling] = useState(false)
  const [created, setCreated] = useState<string>()
  const load = useCallback((signal: AbortSignal) => {
    const filters = new URLSearchParams(query)
    const cursor = cursors.at(-1)
    if (cursor) filters.set('cursor', cursor)
    return readList(request, filters.toString(), signal)
  }, [request, query, cursors])
  const { result, reload } = useRead(load, deny)
  const page = result && 'data' in result ? result.data : undefined
  const processing = page?.processing
  return (
    <>
      {created && <p className="disruptions-feedback" role="status">Disruption confirmed. <Link to={disruptionLink(created)}>Open disruption</Link></p>}
      {!creating && <button type="button" onClick={() => { setCreated(undefined); setCreating(true) }}>New disruption</button>}
      {creating && <CreatePanel request={request} deny={deny} onCreated={(record) => {
        setCreating(false)
        setCreated(record.id)
        setReconciling(false)
        setCursors([])
        setParams({ id: record.id })
        reload()
      }} onCancel={() => { setCreating(false); setReconciling(false) }} onReconcile={() => {
        setQuery('')
        setCursors([])
        setFilterKey((value) => value + 1)
        setReconciling(true)
        reload()
      }} listRefreshed={reconciling && !!page} onResolved={() => setReconciling(false)} />}
      <section aria-label="Disruption list">
        <div className="disruptions-row">
          <h3>Disruption list</h3>
          <button type="button" onClick={reload}>Refresh list</button>
        </div>
        <ListFilters key={filterKey} onApply={(value) => { setQuery(value); setCursors([]) }} />
        {!result && <p role="status">Loading disruptions…</p>}
        {result && 'error' in result && <div>
          <p role="alert">{result.error.message}</p>
          <button type="button" onClick={reload}>Retry list</button>
        </div>}
        {processing?.may_be_out_of_date && <p role="status">Automatic disruption processing is behind. Automatic records may be out of date.</p>}
        {processing && <details>
          <summary>Automatic processing status</summary>
          <dl className="disruptions-values">
            <dt>Last pass</dt><dd>{processing.last_pass_at ? displayTime(processing.last_pass_at) : 'No pass recorded'}</dd>
            <dt>Last processed entry</dt><dd>{processing.last_entry_at ? displayTime(processing.last_entry_at) : 'No entry processed'}</dd>
            <dt>Oldest pending entry</dt><dd>{processing.oldest_pending_at ? displayTime(processing.oldest_pending_at) : 'None reported'}</dd>
          </dl>
        </details>}
        {page?.items.length === 0 && <p>No disruptions match these filters.</p>}
        {page && page.items.length > 0 && <ul className="disruptions-items">
          {page.items.map((item) => <li key={item.id}>
            <Link to={disruptionLink(item.id)} aria-current={selected === item.id ? 'true' : undefined}>
              {item.description}
            </Link>
            <p>{item.status} · {item.origin} · {item.kind} · {item.starts_local}</p>
          </li>)}
        </ul>}
        {(cursors.length > 0 || page?.next_cursor) && <div className="disruptions-row">
          <button type="button" disabled={!cursors.length} onClick={() => setCursors(cursors.slice(0, -1))}>Previous page</button>
          <span>Page {cursors.length + 1}</span>
          <button type="button" disabled={!page?.next_cursor} onClick={() => {
            if (page?.next_cursor) setCursors([...cursors, page.next_cursor])
          }}>Next page</button>
        </div>}
      </section>
      {selected && <DisruptionDetail key={selected} id={selected} request={request} deny={deny} onChanged={reload} />}
    </>
  )
}

// Mount only inside the shared operator/admin guard. The shell remounts on session change,
// which drops account-bound create keys, restricted data and all in-flight responses.
export function DisruptionsPage({ request }: { request: AdminRequest }) {
  const [denied, setDenied] = useState<DisruptionFailure>()
  const deny = useCallback((error: DisruptionFailure) => setDenied(error), [])
  return (
    <section className="disruptions" aria-label="Disruptions">
      <h2>Disruptions</h2>
      {denied ? <p role="alert">{denied.status === 401
        ? 'Your staff session has ended. Sign in again to continue.'
        : 'You do not have permission to access staff disruptions.'}</p>
        : <Workspace request={request} deny={deny} />}
    </section>
  )
}
