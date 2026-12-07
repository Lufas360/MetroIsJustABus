import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import NetworkSources from '../../components/NetworkSources'
import {
  accessLost, dayLabels, dayTypes, emptyFilters, failure, hasScheduleFilters, kinds, labels,
  search, singular, summaryName, timetableKinds,
  type AdminRequest, type Failure, type Filters, type Kind, type Page, type Ref, type Detail,
} from './api'
import { FailureNotice, RecordEditor } from './RecordEditor'
import { ReplacementSteps, recordStep, type Step } from './ReplacementSteps'
import './network.css'

type SearchProps = {
  request: AdminRequest
  kind: Kind
  filters: Filters
  open: (ref: Ref) => void
  onAccessLost: () => void
}

function Inventory({request, kind, filters, open, onAccessLost}: SearchProps) {
  const [results, setResults] = useState<Page>()
  const [error, setError] = useState<Failure>()
  const [load, setLoad] = useState({cursor: null as string | null})
  const [busy, setBusy] = useState(true)

  useEffect(() => {
    const controller = new AbortController()
    void search(request, kind, filters, load.cursor, controller.signal).then((page) => {
      if (controller.signal.aborted) return
      setError(undefined)
      setBusy(false)
      setResults((previous) => {
        if (!load.cursor || !previous) return page
        const seen = new Set(previous.items.map((item) => item.id))
        return {...page, items: [...previous.items, ...page.items.filter((item) => !seen.has(item.id))]}
      })
    }).catch((cause: unknown) => {
      if (controller.signal.aborted) return
      const err = failure(cause)
      if (accessLost(err)) onAccessLost()
      else setError(err)
      setBusy(false)
    })
    return () => controller.abort()
  }, [filters, kind, load, onAccessLost, request])

  function fetchPage(cursor: string | null) {
    setError(undefined)
    setBusy(true)
    setLoad({cursor})
  }

  return <section aria-label="Search results" aria-busy={busy} className="network-results">
    {results?.items.length === 0 && <p>No matching {labels[kind].toLowerCase()}.</p>}
    {results && results.items.length > 0 && <ul>
      {results.items.map((item) => <li key={item.id}>
        <button type="button" onClick={() => open({kind, id: item.id})}>
          <span><strong>{item.id}</strong><span>{summaryName(item)}</span></span>
          <small>{item.in_service ? 'In service' : 'Retired'} · {item.origin}</small>
        </button>
      </li>)}
    </ul>}
    {busy && <p role="status">{load.cursor ? 'Loading more records…' : 'Searching inventory…'}</p>}
    {error && <><FailureNotice error={error} />
      <button type="button" onClick={() => fetchPage(load.cursor)}>Retry search</button>
    </>}
    {results?.next_cursor && !error && <button type="button" disabled={busy}
      onClick={() => fetchPage(results.next_cursor)}>Load more</button>}
  </section>
}

type Workspace = {key: number; kind: Kind; initialId?: string; storedId?: string}

function NetworkWorkspace({request, onAccessLost}: {request: AdminRequest; onAccessLost: () => void}) {
  const [kind, setKind] = useState<Kind>('lines')
  const [filters, setFilters] = useState(emptyFilters)
  const [applied, setApplied] = useState({kind, filters, generation: 0})
  const [workspaces, setWorkspaces] = useState<Workspace[]>([])
  const [active, setActive] = useState<number>()
  const [tracking, setTracking] = useState(false)
  const [steps, setSteps] = useState<Step[]>([])
  const workspaceId = useRef(0)
  const editorPanel = useRef<HTMLElement>(null)

  useEffect(() => {
    if (active !== undefined) editorPanel.current?.focus()
  }, [active])

  function newWorkspace(kind: Kind, id?: string) {
    const key = workspaceId.current++
    setWorkspaces((current) => [...current, {key, kind, initialId: id, storedId: id}])
    setActive(key)
  }

  function open(ref: Ref) {
    const existing = workspaces.find((slot) => slot.kind === ref.kind && slot.storedId === ref.id)
    if (existing) setActive(existing.key)
    else newWorkspace(ref.kind, ref.id)
  }

  function apply(nextKind: Kind, nextFilters: Filters) {
    setApplied((previous) => ({kind: nextKind, filters: nextFilters, generation: previous.generation + 1}))
  }

  function update<K extends keyof Filters>(key: K, value: Filters[K]) {
    setFilters((previous) => ({...previous, [key]: value}))
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    apply(kind, filters)
  }

  function saved(key: number, detail: Detail) {
    setWorkspaces((current) => current.map((slot) => slot.key === key ? {...slot, storedId: detail.id} : slot))
    setApplied((previous) => ({...previous, generation: previous.generation + 1}))
  }

  function closeActive() {
    const remaining = workspaces.filter(({key}) => key !== active)
    setWorkspaces(remaining)
    setActive(remaining.at(-1)?.key)
  }

  return <div className="staff-network">
    <header className="network-heading">
      <div><h1>Network and schedules</h1><p>Search and maintain the staff inventory.</p></div>
      <button type="button" onClick={() => setTracking((value) => !value)}>
        {tracking ? 'Hide replacement steps' : 'Track a replacement'}
      </button>
    </header>
    <div hidden={!tracking}>
      <ReplacementSteps request={request} open={open} onAccessLost={onAccessLost} steps={steps} setSteps={setSteps} />
    </div>
    <div className="network-workspace">
      <section className="network-panel" aria-label="Find network records">
        <h2>Inventory</h2>
        <form onSubmit={submit}>
          <div className="network-fields">
            <label>Record type<select value={kind} onChange={(event) => {
              const next = event.target.value as Kind
              setKind(next)
              setFilters(emptyFilters)
              apply(next, emptyFilters)
            }}>
              {kinds.map((kind) => <option key={kind} value={kind}>{labels[kind]}</option>)}
            </select></label>
            <label>Service status<select value={filters.status} onChange={(event) => update('status', event.target.value as Filters['status'])}>
              <option value="all">All statuses</option><option value="in_service">In service</option><option value="retired">Retired</option>
            </select></label>
          </div>
          <label>Search text<input type="search" value={filters.q} onChange={(event) => update('q', event.target.value)} /></label>
          {hasScheduleFilters(kind) && <div className="network-fields">
            <label>Search timetable kind<select value={filters.timetable_kind} onChange={(event) => update('timetable_kind', event.target.value as Filters['timetable_kind'])}>
              <option value="">All kinds</option>
              {timetableKinds.map((value) => <option value={value} key={value}>{value === 'official' ? 'Official' : 'Derived'}</option>)}
            </select></label>
            <label>Search day type<select value={filters.day_type} onChange={(event) => update('day_type', event.target.value as Filters['day_type'])}>
              <option value="">All day types</option>
              {dayTypes.map((value) => <option value={value} key={value}>{dayLabels[value]}</option>)}
            </select></label>
          </div>}
          <div className="network-actions">
            <button type="submit" className="network-primary">Search</button>
            <button type="button" onClick={() => apply(applied.kind, applied.filters)}>Refresh results</button>
            <button type="button" onClick={() => newWorkspace(kind)}>New {singular[kind]}</button>
          </div>
        </form>
        <Inventory key={applied.generation} request={request} kind={applied.kind} filters={applied.filters} open={open} onAccessLost={onAccessLost} />
      </section>
      <section ref={editorPanel} tabIndex={-1} className="network-panel" aria-label="Record editor">
        <h2>Record editor</h2>
        {workspaces.length === 0 && <p>Select a result or create a record.</p>}
        {workspaces.length > 0 && <div className="network-actions" aria-label="Open records">
          {workspaces.map((slot) => <button key={slot.key} type="button" aria-pressed={slot.key === active}
            onClick={() => setActive(slot.key)}>{slot.storedId ?? `New ${singular[slot.kind]}`}</button>)}
          <button type="button" onClick={closeActive}>Close active editor</button>
        </div>}
        {workspaces.map((slot) => <div key={slot.key} hidden={slot.key !== active}>
          <RecordEditor request={request} kind={slot.kind} initialId={slot.initialId} open={open} onAccessLost={onAccessLost}
            onSaved={(detail) => saved(slot.key, detail)}
            onIntent={(intent, state) => {
              if (tracking || steps.length) setSteps((previous) => recordStep(previous, intent, state))
            }} />
        </div>)}
      </section>
    </div>
    <NetworkSources />
  </div>
}

/** Mounted only within the operator/admin shell guard. A denial drops all restricted state. */
export function NetworkPage({request}: {request: AdminRequest}) {
  const [denied, setDenied] = useState(false)
  const onAccessLost = useCallback(() => setDenied(true), [])
  if (denied) return <section className="staff-network" role="alert">
    <h1>Network access unavailable</h1>
    <p>A current operator or administrator session is required.</p>
  </section>
  return <NetworkWorkspace request={request} onAccessLost={onAccessLost} />
}
