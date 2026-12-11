import { useEffect, useRef, useState, type FormEvent } from 'react'
import { blankDraft, NetworkForm } from './NetworkForm'
import {
  accessLost, applied, failure, intentRef, mutate, readDetail, singular,
  type AdminRequest, type Detail, type Draft, type Failure, type Intent, type Kind, type Ref,
} from './api'

type Props = {
  request: AdminRequest
  kind: Kind
  initialId?: string
  open: (ref: Ref) => void
  onAccessLost: () => void
  onSaved: (detail: Detail) => void
  onIntent: (intent: Intent, state: 'submitted' | 'recorded' | 'refused') => void
}

export function FailureNotice({error, open}: {error: Failure; open?: (ref: Ref) => void}) {
  return <div className="network-failure" role="alert">
    <p>{error.message}</p>
    {error.problems.length > 0 && <ul>
      {error.problems.map(({failed, why, how_to_fix}, index) => <li key={index}>
        <strong>{failed}</strong> · {why} {how_to_fix}
      </li>)}
    </ul>}
    {error.dependencies.length > 0 && <ul>
      {error.dependencies.map((ref) => <li key={`${ref.kind}:${ref.id}`}>
        <button type="button" onClick={() => open?.(ref)}>Open {singular[ref.kind]} {ref.id}</button>
      </li>)}
    </ul>}
  </div>
}

type Recovery = {intent: Intent; result?: {live: Detail | null}; error?: Failure}

export function RecordEditor({request, kind, initialId, open, onAccessLost, onSaved, onIntent}: Props) {
  const [detail, setDetail] = useState<Detail>()
  const [draft, setDraft] = useState<Draft>(() => blankDraft(kind))
  const [id, setId] = useState(initialId ?? '')
  const [readError, setReadError] = useState<Failure>()
  const [readAttempt, setReadAttempt] = useState(0)
  const [writeError, setWriteError] = useState<Failure>()
  const [recovery, setRecovery] = useState<Recovery>()
  const [busy, setBusy] = useState(false)
  const [confirmRetire, setConfirmRetire] = useState(false)
  const [notice, setNotice] = useState('')
  const operation = useRef<AbortController | null>(null)

  useEffect(() => () => operation.current?.abort(), [])
  useEffect(() => {
    if (!initialId) return
    const controller = new AbortController()
    void readDetail(request, {kind, id: initialId}, controller.signal).then((item) => {
      if (controller.signal.aborted) return
      setDetail(item)
      setDraft(item)
      setReadError(undefined)
    }).catch((cause: unknown) => {
      if (controller.signal.aborted) return
      const error = failure(cause)
      if (accessLost(error)) onAccessLost()
      else setReadError(error)
    })
    return () => controller.abort()
  }, [initialId, kind, onAccessLost, readAttempt, request])

  function record(item: Detail, message: string) {
    setDetail(item)
    setDraft(item)
    setRecovery(undefined)
    setWriteError(undefined)
    setConfirmRetire(false)
    setNotice(message)
    onSaved(item)
  }

  async function write(intent: Intent) {
    if (operation.current) return
    const controller = new AbortController()
    operation.current = controller
    setBusy(true)
    setNotice('')
    setWriteError(undefined)
    setConfirmRetire(false)
    onIntent(intent, 'submitted')
    try {
      const item = await mutate(request, intent, controller.signal)
      if (controller.signal.aborted) return
      onIntent(intent, 'recorded')
      const message = item.in_service ? 'Saved.' : 'The record is retired.'
      record(item, message)
    } catch (cause) {
      if (controller.signal.aborted) return
      const error = failure(cause)
      if (accessLost(error)) {
        onAccessLost()
        return
      }
      setWriteError(error)
      const uncertain = !error.status || error.status >= 500 || error.status === 408
      if (!uncertain) onIntent(intent, 'refused')
      if (uncertain || error.code === 'version_conflict' || error.code === 'already_exists') {
        setRecovery({intent})
      }
    } finally {
      if (!controller.signal.aborted) {
        operation.current = null
        setBusy(false)
      }
    }
  }

  async function reconcile(intent: Intent) {
    if (operation.current) return
    const controller = new AbortController()
    operation.current = controller
    setBusy(true)
    setRecovery({intent})
    try {
      const live = await readDetail(request, intentRef(intent), controller.signal)
      if (controller.signal.aborted) return
      if (applied(intent, live)) {
        onIntent(intent, 'recorded')
        record(live, live.in_service ? 'The submitted values are stored.' : 'The record is retired.')
      } else {
        setRecovery({intent, result: {live}})
      }
    } catch (cause) {
      if (controller.signal.aborted) return
      const error = failure(cause)
      if (accessLost(error)) onAccessLost()
      else if (error.status === 404) setRecovery({intent, result: {live: null}})
      else setRecovery({intent, error})
    } finally {
      if (!controller.signal.aborted) {
        operation.current = null
        setBusy(false)
      }
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (recovery || (detail && !detail.in_service)) return
    if (!detail && (!/^[a-zA-Z0-9.-]{1,64}$/.test(id) || id === '.' || id === '..')) {
      setWriteError(failure({
        status: 422,
        message: 'Enter 1–64 letters, digits, hyphens or dots for the ID. The ID cannot be "." or "..".',
      }))
      return
    }
    void write(detail
      ? {action: 'edit', id: detail.id, version: detail.version, draft}
      : {action: 'create', id, draft})
  }

  if (initialId && !detail) {
    if (readError) return <><FailureNotice error={readError} />
      <button type="button" onClick={() => { setReadError(undefined); setReadAttempt((value) => value + 1) }}>Retry detail</button>
    </>
    return <p role="status">Loading {singular[kind]} {initialId}…</p>
  }

  const latest = recovery?.result?.live
  const canRetire = detail?.in_service && !recovery && !busy
  return <>
    <h3>{detail ? `${singular[kind]} ${detail.id}` : `New ${singular[kind]}`}</h3>
    {detail && <p className="network-note">{detail.in_service ? 'In service' : 'Retired'} · {detail.origin} · version {detail.version}</p>}
    {notice && <p className="network-confirmation" role="status">{notice}</p>}
    {writeError && <FailureNotice error={writeError} open={open} />}
    {recovery && <section className="network-recovery" aria-label="Review write outcome">
      <h4>Review write outcome</h4>
      {!recovery.result && <p>Read the current record before retrying. Your draft is still available.</p>}
      {recovery.error && <FailureNotice error={recovery.error} />}
      {!recovery.result && <button type="button" disabled={busy} onClick={() => void reconcile(recovery.intent)}>Check saved state</button>}
      {recovery.result && !latest && <p>The submitted ID is missing from staff detail.</p>}
      {latest && <>
        <p>Current version {latest.version} · {latest.in_service ? 'In service' : 'Retired'}</p>
        <details open><summary>Stored values</summary><pre>{JSON.stringify(latest.values, null, 2)}</pre></details>
      </>}
      {latest?.in_service && recovery.intent.action !== 'create' &&
        <button type="button" onClick={() => {
          setDetail(latest)
          setRecovery(undefined)
          setWriteError(undefined)
          setNotice('Review your draft before submitting it with the current version.')
        }}>Use current version and keep draft</button>}
      {latest && recovery.intent.action !== 'create' &&
        <button type="button" onClick={() => {
          record(latest, 'Loaded the current record.')
        }}>Load stored values</button>}
      {recovery.result && recovery.intent.action === 'create' && <button type="button" onClick={() => {
        if (latest) setId('')
        setRecovery(undefined)
        setWriteError(undefined)
        setNotice(latest ? 'Choose a new ID for this draft.' : 'You can review and retry the same draft.')
      }}>{latest ? 'Choose another ID' : 'Return to draft'}</button>}
      {recovery.result && !latest && recovery.intent.action !== 'create' &&
        <button type="button" disabled={busy} onClick={() => void reconcile(recovery.intent)}>Check again</button>}
    </section>}
    <form onSubmit={submit}>
      <fieldset className="network-inputs" disabled={busy || Boolean(recovery) || detail?.in_service === false}>
        {!detail && <label>Record ID<input required maxLength={64} value={id} onChange={(event) => setId(event.target.value)} /></label>}
        <NetworkForm draft={draft} onChange={setDraft} editing={Boolean(detail)}
          snapshot={detail?.origin === 'snapshot'} open={open} />
        {(!detail || detail.in_service) && <div className="network-actions">
          <button type="submit" className="network-primary">{detail ? 'Save changes' : 'Create record'}</button>
          {detail?.in_service && <button type="button" onClick={() => setConfirmRetire(true)}>Retire…</button>}
        </div>}
      </fieldset>
    </form>
    {busy && <p role="status">Waiting for the server…</p>}
    {confirmRetire && canRetire && <section className="network-recovery" aria-label="Confirm retirement">
      <p>Retire {detail.id}? Its identity and history will be retained. Retirement is permanent.</p>
      <div className="network-actions">
        <button type="button" onClick={() => void write({action: 'retire', id: detail.id, version: detail.version, kind})}>Confirm retirement</button>
        <button type="button" onClick={() => setConfirmRetire(false)}>Cancel</button>
      </div>
    </section>}
  </>
}
