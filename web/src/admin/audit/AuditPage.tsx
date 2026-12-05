import { useCallback, useEffect, useRef, useState } from 'react'
import { AdminApiError, type AdminRequest } from '../api'
import AuditFilters, { eventLabel } from './AuditFilters'
import { readAudit, type AuditEntry, type AuditFilters as Filters, type AuditResponse } from './api'
import './audit.css'

const emptyFilters: Filters = { actor: '', subject: '', kind: '', from: '', to: '' }

interface Query {
  filters: Filters
  cursor?: string
  page: number
}

type ReadError = 'access' | 'validation' | 'timeout' | 'unavailable'
const errorText: Record<ReadError, string> = {
  access: 'O acesso ao registo de auditoria foi recusado.',
  validation: 'A consulta foi recusada. Verifique os identificadores e as datas, ou atualize os resultados para reiniciar a paginação.',
  timeout: 'A consulta excedeu o tempo limite. Tente novamente.',
  unavailable: 'Não foi possível carregar o registo de auditoria. Tente novamente.',
}

function firstPage(filters: Filters): Query {
  return { filters, page: 1 }
}

// FR-41/46: the shell gates entry; the audit API owns projection, authorization and ordering.
export default function AuditPage({ request }: { request: AdminRequest }) {
  const [draft, setDraft] = useState(emptyFilters)
  const [query, setQuery] = useState(() => firstPage(emptyFilters))
  const [result, setResult] = useState<{ page: number; response: AuditResponse } | null>(null)
  const [failure, setFailure] = useState<ReadError | null>(null)
  const [loading, setLoading] = useState(true)
  const pending = useRef<AbortController | null>(null)

  const read = useCallback(async (next: Query, controller: AbortController) => {
    const { signal } = controller
    try {
      const response = await readAudit(request, next.filters, next.cursor, signal)
      if (!signal.aborted) setResult({ page: next.page, response })
    } catch (error) {
      if (signal.aborted) return
      if (error instanceof AdminApiError && (error.status === 401 || error.status === 403)) {
        setResult(null)
        setDraft(emptyFilters)
        setQuery(firstPage(emptyFilters))
        setFailure('access')
      } else if (error instanceof AdminApiError && error.status === 422) {
        setFailure('validation')
      } else if (error instanceof DOMException && error.name === 'TimeoutError') {
        setFailure('timeout')
      } else {
        setFailure('unavailable')
      }
    } finally {
      if (!signal.aborted) {
        pending.current = null
        setLoading(false)
      }
    }
  }, [request])

  useEffect(() => {
    const controller = new AbortController()
    pending.current = controller
    void Promise.resolve().then(() => {
      if (!controller.signal.aborted) return read(firstPage(emptyFilters), controller)
    })
    return () => {
      pending.current?.abort()
      pending.current = null
    }
  }, [read])

  function navigate(next: Query, reset: boolean) {
    if (pending.current && !reset) return
    pending.current?.abort()
    const controller = new AbortController()
    pending.current = controller
    setQuery(next)
    if (reset) setResult(null)
    setFailure(null)
    setLoading(true)
    void read(next, controller)
  }

  const cursor = result?.response.next_cursor
  const canRetry = failure === 'unavailable' || failure === 'timeout'
  const dirty = Object.keys(draft).some(field => {
    const filter = field as keyof Filters
    return draft[filter] !== query.filters[filter]
  })
  return <div className="audit-page">
    <h2>Registo de auditoria</h2>
    {failure !== 'access' && <AuditFilters draft={draft} onChange={setDraft}
      onApply={() => navigate(firstPage(draft), true)}
      onClear={() => {
        setDraft(emptyFilters)
        navigate(firstPage(emptyFilters), true)
      }}
      onRefresh={() => navigate(firstPage(query.filters), true)} loading={loading} dirty={dirty} />}
    {failure && <p role="alert">{errorText[failure]}</p>}
    {canRetry && <button onClick={() => navigate(query, false)}>Tentar novamente</button>}
    {loading && <p role="status">A carregar o registo…</p>}
    {result && <section aria-label="Resultados de auditoria" aria-busy={loading}>
      {result.response.items.length === 0
        ? <p>Sem registos para estes filtros.</p>
        : <ol className="audit-results">{result.response.items.map(entry =>
          <AuditRow key={`${entry.id}:${entry.occurred_at}`} entry={entry} />)}</ol>}
      <div className="audit-actions">
        <p>Página {result.page}</p>
        {cursor !== undefined && <button disabled={loading || failure !== null}
          onClick={() => navigate({ filters: query.filters, page: result.page + 1, cursor }, false)}>
          Página seguinte
        </button>}
      </div>
    </section>}
  </div>
}

function AuditRow({ entry }: { entry: AuditEntry }) {
  const { actor, subject } = entry
  const [valuesOpen, setValuesOpen] = useState(false)
  return <li className="audit-row">
    <h3>{eventLabel(entry.kind)}</h3>
    <dl>
      <dt>Data e hora (Europe/Lisbon)</dt>
      <dd><time dateTime={entry.occurred_at}>{entry.occurred_at_local}</time></dd>
      <dt>Autor</dt>
      <dd>{[actor.kind, actor.id, actor.label, actor.role].filter(value => value !== undefined).join(' · ')}</dd>
      {subject && <>
        <dt>Alvo</dt>
        <dd>{[subject.kind, subject.id, subject.label].filter(value => value !== undefined).join(' · ')}</dd>
      </>}
      {entry.address !== undefined && <><dt>Endereço</dt><dd>{entry.address}</dd></>}
    </dl>
    {(entry.before !== undefined || entry.after !== undefined) &&
      <details onToggle={event => setValuesOpen(event.currentTarget.open)}>
        <summary>Valores da alteração</summary>
        {valuesOpen && <dl>
          {entry.before !== undefined && <><dt>Antes</dt><dd><pre>{JSON.stringify(entry.before, null, 2)}</pre></dd></>}
          {entry.after !== undefined && <><dt>Depois</dt><dd><pre>{JSON.stringify(entry.after, null, 2)}</pre></dd></>}
        </dl>}
      </details>}
  </li>
}
