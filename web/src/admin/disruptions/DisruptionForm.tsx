import { useCallback, useId, useState, type FormEvent } from 'react'
import type { LineSummary, StopSummary, TripsAnswer } from '../../api/types'
import {
  instantMicros, kinds, scopeKinds,
  type AdminRequest, type DisruptionFailure, type DisruptionInput, type Scope,
} from './api'
import { lisbonCivilTimestamp, lisbonYear } from '../../lisbonTime'
import { useRead } from './requests'

export interface Draft extends Omit<DisruptionInput, 'ends_at'> {
  ends_at: string
  reactivate: boolean
}

export const initialDraft: Draft = {
  kind: 'delay', scopes: [{ kind: 'line', id: '' }], description: '',
  starts_at: '', ends_at: '', reactivate: false,
}

function inputOf(draft: Draft): DisruptionInput {
  const { kind, scopes, starts_at, ends_at, description } = draft
  const year = lisbonYear()
  const timestamp = (value: string) => lisbonCivilTimestamp(value.trim(), year) ?? value.trim()
  return { kind, scopes: scopes.map((scope) => ({ ...scope, id: scope.id.trim() })),
    starts_at: timestamp(starts_at), ends_at: timestamp(ends_at) || null, description }
}

function validation(input: DisruptionInput) {
  if (!input.description.trim() || Array.from(input.description).length > 500) {
    return 'Enter a description between 1 and 500 characters.'
  }
  if (input.description.split('\n').some((line) => /\p{Cc}/u.test(line))) {
    return 'Use plain text with line breaks as the only control characters.'
  }
  if (input.scopes.some(({ id }) => !id || Array.from(id).length > 64)) {
    return 'Enter an identifier of 1 to 64 characters for each scope.'
  }
  if (new Set(input.scopes.map(({ kind, id }) => `${kind}:${id}`)).size !== input.scopes.length) {
    return 'Each scope must be unique.'
  }
  const start = instantMicros(input.starts_at)
  const end = input.ends_at === null ? null : instantMicros(input.ends_at)
  if (start === null || (input.ends_at !== null && end === null)) {
    return 'Introduz uma data e hora válidas em Lisboa. Se a hora se repetir, usa um timestamp com desvio UTC, por exemplo 2026-10-25T01:30:00+01:00.'
  }
  if (end !== null && end <= start) return 'The end must be after the start.'
}

type LookupProps = {
  request: AdminRequest
  deny: (error: DisruptionFailure) => void
}

function TripLookup({ request, deny, listId, line }: LookupProps & { listId: string; line: string }) {
  const [query, setQuery] = useState<{ line: string; date: string }>()
  const load = useCallback((signal: AbortSignal) => query
    ? request<TripsAnswer>(`/api/v1/trips?${new URLSearchParams(query)}`, { signal })
    : Promise.resolve(null), [query, request])
  const { result, reload } = useRead(load, deny)
  const answer = result && 'data' in result ? result.data : null
  return (
    <details>
      <summary>Find a planned trip</summary>
      <div className="disruptions-row">
        <label>Trip line ID <input name="lookup-line" list={line} /></label>
        <label>Service date <input name="lookup-date" type="date" /></label>
        <button type="button" onClick={(event) => {
          const form = event.currentTarget.form
          if (!form) return
          const values = new FormData(form)
          const line = String(values.get('lookup-line') ?? '').trim()
          const date = String(values.get('lookup-date') ?? '')
          if (line && date) setQuery({ line, date })
        }}>Find trips</button>
      </div>
      {query && !result && <p role="status">Finding trips…</p>}
      {result && 'error' in result && <p role="alert">{result.error.message}{' '}
        <button type="button" onClick={reload}>Retry trip lookup</button></p>}
      {answer && <p role="status">{answer.trips.length
        ? 'Planned trip IDs are available in the Trip ID field.'
        : 'No trips were returned for that line and service date.'}</p>}
      <datalist id={listId}>
        {answer?.trips.map(({ planned_trip_id, dated_trip_id }) =>
          <option key={dated_trip_id} value={planned_trip_id} />)}
      </datalist>
    </details>
  )
}

interface FormProps extends LookupProps {
  draft: Draft
  onChange: (draft: Draft) => void
  onSubmit: (input: DisruptionInput) => void
  disabled: boolean
  submitLabel: string
  allowReactivate?: boolean
}

export function DisruptionForm({
  request, deny, draft, onChange, onSubmit, disabled, submitLabel, allowReactivate,
}: FormProps) {
  const id = useId()
  const [invalid, setInvalid] = useState<string>()
  const hasLines = draft.scopes.some((scope) => scope.kind === 'line' || scope.kind === 'trip')
  const hasStops = draft.scopes.some((scope) => scope.kind === 'stop')
  const loadLines = useCallback((signal: AbortSignal) =>
    hasLines ? request<LineSummary[]>('/api/v1/lines', { signal }) : Promise.resolve([]), [hasLines, request])
  const loadStops = useCallback((signal: AbortSignal) =>
    hasStops ? request<StopSummary[]>('/api/v1/stops', { signal }) : Promise.resolve([]), [hasStops, request])
  const lines = useRead(loadLines, deny)
  const stops = useRead(loadStops, deny)
  function updateScope(index: number, patch: Partial<Scope>) {
    onChange({ ...draft, scopes: draft.scopes.map((scope, position) => position === index ? { ...scope, ...patch } : scope) })
  }
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (disabled) return
    const input = inputOf(draft)
    const issue = validation(input)
    setInvalid(issue)
    if (!issue) onSubmit(input)
  }
  return (
    <form className="disruptions-form" onSubmit={submit}>
      <fieldset disabled={disabled}>
        <legend>Disruption details</legend>
        <label>Kind
          <select value={draft.kind} onChange={(event) => onChange({ ...draft, kind: event.target.value as Draft['kind'] })}>
            {kinds.map((kind) => <option key={kind}>{kind}</option>)}
          </select>
        </label>
        <label>Description
          <textarea rows={3} value={draft.description} onChange={(event) => onChange({ ...draft, description: event.target.value })} />
        </label>
        <div className="disruptions-row">
          <label>Starts at <input value={draft.starts_at} placeholder="DD/MM HH:mm" aria-describedby={`${id}-time`}
            onChange={(event) => onChange({ ...draft, starts_at: event.target.value })} /></label>
          <label>Ends at (optional) <input value={draft.ends_at} placeholder="DD/MM HH:mm" aria-describedby={`${id}-time`}
            onChange={(event) => onChange({ ...draft, ends_at: event.target.value })} /></label>
        </div>
        <p id={`${id}-time`}>Hora de Lisboa. Usa dia/mês e hora, por exemplo 09/12 22:30. Ano assumido: {lisbonYear()}. Para outro ano, usa DD/MM/AAAA HH:mm.</p>
        <fieldset>
          <legend>Affected lines, stops or planned trips</legend>
          {draft.scopes.map((scope, index) => (
            <div className="disruptions-row" key={index}>
              <label>Scope {index + 1} type
                <select value={scope.kind} onChange={(event) => updateScope(index, { kind: event.target.value as Scope['kind'], id: '' })}>
                  {scopeKinds.map((kind) => <option key={kind}>{kind}</option>)}
                </select>
              </label>
              <label>{scope.kind === 'trip' ? 'Trip' : scope.kind === 'line' ? 'Line' : 'Stop'} ID
                <input list={`${id}-${scope.kind}`} value={scope.id} onChange={(event) => updateScope(index, { id: event.target.value })} />
              </label>
              <button type="button" disabled={draft.scopes.length === 1} aria-label={`Remove scope ${index + 1}`}
                onClick={() => onChange({ ...draft, scopes: draft.scopes.filter((_, position) => position !== index) })}>Remove</button>
            </div>
          ))}
          <button type="button" disabled={draft.scopes.length >= 20}
            onClick={() => onChange({ ...draft, scopes: [...draft.scopes, { kind: 'line', id: '' }] })}>Add scope</button>
          <datalist id={`${id}-line`}>
            {lines.result && 'data' in lines.result && lines.result.data.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
          </datalist>
          <datalist id={`${id}-stop`}>
            {stops.result && 'data' in stops.result && stops.result.data.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
          </datalist>
          {lines.result && 'error' in lines.result && <p role="status">Line suggestions unavailable.{' '}
            <button type="button" onClick={lines.reload}>Retry lines</button></p>}
          {stops.result && 'error' in stops.result && <p role="status">Stop suggestions unavailable.{' '}
            <button type="button" onClick={stops.reload}>Retry stops</button></p>}
          {draft.scopes.some(({ kind }) => kind === 'trip') &&
            <TripLookup request={request} deny={deny} listId={`${id}-trip`} line={`${id}-line`} />}
        </fieldset>
        {allowReactivate && <>
          <label><input type="checkbox" checked={draft.reactivate}
            onChange={(event) => onChange({ ...draft, reactivate: event.target.checked })} /> Reactivate this disruption</label>
          {draft.reactivate && <p>Set an end time in the future or clear the end time to keep the disruption open.</p>}
        </>}
        {invalid && <p role="alert">{invalid}</p>}
        <button type="submit">{submitLabel}</button>
      </fieldset>
    </form>
  )
}
