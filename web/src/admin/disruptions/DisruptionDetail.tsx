import { useCallback, useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  changeDisruption, displayTime, disruptionLink, editInstant, outcomeUnknown, readDetail, reflectsIntent,
  type AdminRequest, type DisruptionFailure, type StaffDisruption, type VersionedIntent,
} from './api'
import { DisruptionForm, type Draft } from './DisruptionForm'
import { useRead, useWrite } from './requests'

interface Props {
  id: string
  request: AdminRequest
  deny: (error: DisruptionFailure) => void
  onChanged: () => void
}

function draftFrom(item: StaffDisruption): Draft {
  return {
    kind: item.kind, scopes: item.scopes, description: item.description,
    starts_at: editInstant(item.starts_at, item.starts_local),
    ends_at: item.ends_at && item.ends_local ? editInstant(item.ends_at, item.ends_local) : '',
    reactivate: false,
  }
}

function DisruptionValues({ item }: { item: StaffDisruption }) {
  return (
    <dl className="disruptions-values">
      <dt>Status</dt><dd>{item.status} · version {item.version}</dd>
      <dt>Origin</dt><dd>{item.origin}</dd>
      <dt>Source</dt><dd>{item.source}{item.operator_controlled && ' · operator controlled'}</dd>
      <dt>Kind</dt><dd>{item.kind}</dd>
      <dt>Description</dt><dd className="disruptions-description">{item.description}</dd>
      <dt>Period in Lisbon</dt><dd>{item.starts_local} to {item.ends_local ?? 'no scheduled end'}</dd>
      <dt>Scopes</dt><dd><ul>{item.scopes.map(({ kind, id }) => <li key={`${kind}:${id}`}>{kind} · {id}</li>)}</ul></dd>
      {item.dated_trip_id && <><dt>Dated trip</dt><dd>{item.dated_trip_id}</dd></>}
      {item.delay_seconds !== null && <><dt>Last applied delay</dt><dd>{item.delay_seconds} seconds</dd></>}
      {item.close_pending_since && <><dt>Pending automatic closure since</dt><dd>{displayTime(item.close_pending_since)}</dd></>}
      {item.close_cause && <><dt>Close cause</dt><dd>{item.close_cause.replaceAll('_', ' ')}</dd></>}
      {item.replaced_by && <><dt>Replaced by</dt><dd><Link to={disruptionLink(item.replaced_by)}>{item.replaced_by}</Link></dd></>}
    </dl>
  )
}

export function DisruptionDetail({ id, request, deny, onChanged }: Props) {
  const heading = useRef<HTMLHeadingElement>(null)
  useEffect(() => heading.current?.focus(), [])
  const load = useCallback((signal: AbortSignal) => readDetail(request, id, signal), [request, id])
  const { result, reload } = useRead(load, deny)
  const detail = result && 'data' in result ? result.data : undefined
  const [draft, setDraft] = useState<Draft>()
  const [message, setMessage] = useState('')
  const [error, setError] = useState<DisruptionFailure>()
  const [recovery, setRecovery] = useState<VersionedIntent>()
  const [checked, setChecked] = useState(false)
  const [confirm, setConfirm] = useState<'close' | 'dismiss'>()
  const write = useWrite(deny)

  function submit(intent: VersionedIntent) {
    if (!detail || recovery || detail.status === 'dismissed') return
    void write.run((signal) => {
      setConfirm(undefined)
      setMessage('')
      setError(undefined)
      return changeDisruption(request, detail, intent, signal)
    }, () => {
      setDraft(undefined)
      setMessage(intent.action === 'edit' ? 'Disruption saved.' : intent.action === 'close' ? 'Disruption closed.' : 'Disruption dismissed.')
      reload()
      onChanged()
    }, (failure) => {
      setError(failure)
      if (outcomeUnknown(failure) || failure.code === 'version_conflict' || failure.code === 'dismissed_is_final') {
        setRecovery(intent)
        const conflict = failure.code === 'version_conflict' || failure.code === 'dismissed_is_final'
        setChecked(conflict)
        if (conflict) reload()
      }
    })
  }

  function checkLatest() {
    setChecked(true)
    reload()
    onChanged()
  }

  const compared = recovery && checked && detail
  const matches = compared && reflectsIntent(detail, recovery)
  return (
    <section aria-label="Disruption detail">
      <div className="disruptions-row">
        <h3 ref={heading} tabIndex={-1}>Disruption detail</h3>
        <Link to={disruptionLink()}>Back to list</Link>
      </div>
      <p className="disruptions-id">{id}</p>
      {message && <p role="status" className="disruptions-feedback">{message}</p>}
      {error && <div role="alert">
        <p>{outcomeUnknown(error)
          ? 'The outcome of this change is unknown. Check the latest detail and history before taking another action.'
          : error.message}</p>
        {error.newerId && <Link to={disruptionLink(error.newerId)}>Open newer disruption</Link>}
      </div>}
      {recovery && !checked && <button type="button" onClick={checkLatest}>Check latest detail</button>}
      {!result && <p role="status">Loading disruption detail…</p>}
      {result && 'error' in result && <div>
        <p role="alert">{result.error.message}</p>
        <button type="button" onClick={reload}>Retry detail</button>
      </div>}
      {detail && <DisruptionValues item={detail} />}
      {!detail && error?.current && <>
        <h4>Values returned with the conflict</h4>
        <DisruptionValues item={error.current} />
      </>}
      {compared && <div>
        <p role="status">{matches
          ? 'The current record reflects your requested change. Review its history below.'
          : 'The current record differs from your requested change. Review these values and the history before deciding what to do.'}</p>
        <button type="button" onClick={() => {
          setRecovery(undefined)
          setChecked(false)
          setError(undefined)
          if (matches) setDraft(undefined)
        }}>{matches ? 'Finish reconciliation' : 'Use this version for the next action'}</button>
      </div>}
      {detail && !draft && !recovery && detail.status !== 'dismissed' && (
        <div className="disruptions-row">
          <button type="button" disabled={write.busy} onClick={() => {
            setConfirm(undefined)
            setDraft(draftFrom(detail))
          }}>Edit</button>
          {detail.status === 'active' && <button type="button" disabled={write.busy} onClick={() => setConfirm('close')}>Close</button>}
          <button type="button" disabled={write.busy} onClick={() => setConfirm('dismiss')}>Dismiss</button>
        </div>
      )}
      {confirm && <div className="disruptions-confirm">
        <p>{confirm === 'dismiss' ? 'Dismiss this disruption permanently?' : 'Close this disruption?'}</p>
        <div className="disruptions-row">
          <button type="button" onClick={() => submit({ action: confirm })}>{confirm === 'dismiss' ? 'Confirm dismissal' : 'Confirm closure'}</button>
          <button type="button" onClick={() => setConfirm(undefined)}>Cancel</button>
        </div>
      </div>}
      {detail?.status === 'dismissed' && <p>Dismissal is permanent.</p>}
      {draft && <div>
        <h4>Edit draft</h4>
        <DisruptionForm request={request} deny={deny} draft={draft} onChange={setDraft}
          disabled={write.busy || !!recovery || !detail || detail.status === 'dismissed'}
          allowReactivate={detail?.status === 'closed'} submitLabel={write.busy ? 'Saving…' : 'Save change'}
          onSubmit={(input) => submit({ action: 'edit', input, reactivate: draft.reactivate && detail?.status === 'closed' })} />
        <button type="button" disabled={write.busy || !!recovery} onClick={() => {
          setDraft(undefined)
          setError(undefined)
        }}>Discard edit draft</button>
      </div>}
      {detail && <section aria-label="Change history">
        <h4>Change history</h4>
        {detail.history.length === 0 ? <p>No changes recorded.</p> : <ol className="disruptions-history">
          {detail.history.map((change, index) => (
            <li key={`${change.occurred_at}-${index}`}>
              <p><time dateTime={change.occurred_at}>{displayTime(change.occurred_at)}</time> · {change.cause.replaceAll('_', ' ')}</p>
              <p>{change.actor_id ?? 'System'} · {change.published ? 'Publication recorded' : 'No publication recorded'}</p>
              <details><summary>Before and after</summary>
                <h5>Before</h5><pre>{JSON.stringify(change.before, null, 2)}</pre>
                <h5>After</h5><pre>{JSON.stringify(change.after, null, 2)}</pre>
              </details>
            </li>
          ))}
        </ol>}
      </section>}
    </section>
  )
}
