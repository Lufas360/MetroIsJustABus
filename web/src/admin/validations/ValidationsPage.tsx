import { useState, type FormEvent } from 'react'
import type { AdminRequest } from '../api'
import { addDays, lisbonDay, lisbonDayStart, lisbonTime } from '../lisbon'
import { readErrorText, useAdminRead } from '../useAdminRead'
import '../data.css'

// Shapes of specs/007-qr-validation/contracts/validation-api.md (QRV-013).
interface ValidationItem {
  id: number
  occurred_at: string
  kind: 'first' | 'transfer' | 'rescan' | 'rejected'
  reason?: 'expired' | 'used' | 'invalid' | 'unknown'
  ticket_id?: string
  validator_id: string
  bus_id: string
}
interface ValidationPageBody { items: ValidationItem[]; next_cursor?: string }
interface Stats {
  journeys: number
  first: number
  transfer: number
  rescan: number
  rejected: Record<NonNullable<ValidationItem['reason']>, number>
}

const MAX_DAYS = 31
const kindText: Record<ValidationItem['kind'], string> = {
  first: 'Primeira validação', transfer: 'Nova viagem', rescan: 'Releitura', rejected: 'Recusada',
}
const reasonText: Record<NonNullable<ValidationItem['reason']>, string> = {
  expired: 'expirado', used: 'anulado', invalid: 'código inválido', unknown: 'bilhete desconhecido',
}

interface Filters { from: string; to: string; result: string; bus: string; ticket: string }

function today(): Filters {
  const date = lisbonDay(new Date())
  return { from: date, to: date, result: '', bus: '', ticket: '' }
}

/** Both days are included: the API takes an exclusive end. */
function period({ from, to }: Filters) {
  return { from: lisbonDayStart(from), to: lisbonDayStart(addDays(to, 1)) }
}

function listPath(filters: Filters, cursor?: string) {
  const params = new URLSearchParams(period(filters))
  if (filters.result.startsWith('reason:')) params.set('reason', filters.result.slice(7))
  else if (filters.result) params.set('kind', filters.result)
  if (filters.bus.trim()) params.set('bus_id', filters.bus.trim())
  if (filters.ticket.trim()) params.set('ticket_id', filters.ticket.trim())
  if (cursor !== undefined) params.set('cursor', cursor)
  return `/api/v1/admin/validations?${params}`
}

function problem({ from, to }: Filters): string {
  if (!from || !to) return 'Indique as duas datas.'
  if (to < from) return 'A data final não pode ser anterior à inicial.'
  if (to >= addDays(from, MAX_DAYS)) return `O período pode ter no máximo ${MAX_DAYS} dias.`
  return ''
}

// FR-39: validation history and statistics for operators and administrators.
export default function ValidationsPage({ request }: { request: AdminRequest }) {
  const [draft, setDraft] = useState(today)
  const [applied, setApplied] = useState(draft)
  const [cursors, setCursors] = useState<string[]>([])
  const [invalid, setInvalid] = useState('')
  const stats = useAdminRead<Stats>(request, `/api/v1/admin/validations/stats?${new URLSearchParams(period(applied))}`)
  const list = useAdminRead<ValidationPageBody>(request, listPath(applied, cursors.at(-1)))

  function apply(event: FormEvent) {
    event.preventDefault()
    const message = problem(draft)
    setInvalid(message)
    if (message) return
    setApplied(draft)
    setCursors([])
    stats.reload()
    list.reload()
  }
  const change = (field: keyof Filters) => (event: { target: { value: string } }) =>
    setDraft({ ...draft, [field]: event.target.value })
  const next = list.data?.next_cursor

  return <div>
    <h2>Validações</h2>
    <form className="data-filters" onSubmit={apply}>
      <label>De<input type="date" required value={draft.from} onChange={change('from')} /></label>
      <label>Até (inclusive)<input type="date" required value={draft.to} onChange={change('to')} /></label>
      <label>Resultado
        <select value={draft.result} onChange={change('result')}>
          <option value="">Todos</option>
          {Object.entries(kindText).map(([kind, text]) => <option key={kind} value={kind}>{text}</option>)}
          {Object.entries(reasonText).map(([reason, text]) => <option key={reason} value={`reason:${reason}`}>Recusada: {text}</option>)}
        </select>
      </label>
      <label>Autocarro<input value={draft.bus} maxLength={64} autoComplete="off" onChange={change('bus')} /></label>
      <label>Identificador do bilhete<input value={draft.ticket} autoComplete="off" onChange={change('ticket')} /></label>
      <button>Consultar</button>
      {invalid && <p role="alert">{invalid}</p>}
    </form>

    <section aria-label="Estatísticas" aria-busy={stats.loading}>
      <h3>Totais do período</h3>
      <p>Os totais contam todas as validações do período, sem os restantes filtros.</p>
      {stats.error !== undefined && <p role="alert">Estatísticas: {readErrorText(stats.error)}</p>}
      {stats.data && <dl className="data-totals">
        <Total label="Viagens" value={stats.data.journeys} />
        <Total label="Primeiras validações" value={stats.data.first} />
        <Total label="Novas viagens" value={stats.data.transfer} />
        <Total label="Releituras" value={stats.data.rescan} />
        {Object.entries(reasonText).map(([reason, text]) =>
          <Total key={reason} label={`Recusadas: ${text}`} value={stats.data!.rejected[reason as keyof Stats['rejected']]} />)}
      </dl>}
    </section>

    <section aria-label="Histórico" aria-busy={list.loading}>
      <h3>Histórico</h3>
      {list.error !== undefined && <p role="alert">Histórico: {readErrorText(list.error)}</p>}
      {list.loading && <p role="status">A carregar…</p>}
      {list.data?.items.length === 0 && <p>Sem validações para estes filtros.</p>}
      {list.data && list.data.items.length > 0 && <div className="data-table"><table>
        <thead><tr><th>Data e hora</th><th>Resultado</th><th>Autocarro</th><th>Validador</th><th>Bilhete</th></tr></thead>
        <tbody>{list.data.items.map(item => <tr key={item.id}>
          <td><time dateTime={item.occurred_at}>{lisbonTime(item.occurred_at)}</time></td>
          <td>{kindText[item.kind]}{item.reason && `: ${reasonText[item.reason]}`}</td>
          <td>{item.bus_id}</td>
          <td>{item.validator_id}</td>
          <td>{item.ticket_id ? <code>{item.ticket_id}</code> : '—'}</td>
        </tr>)}</tbody>
      </table></div>}
      <div className="data-actions">
        <span>Página {cursors.length + 1}</span>
        {cursors.length > 0 && <button onClick={() => setCursors(cursors.slice(0, -1))}>Página anterior</button>}
        {next !== undefined && <button disabled={list.loading} onClick={() => setCursors([...cursors, next])}>Página seguinte</button>}
        <button disabled={list.loading || stats.loading} onClick={() => { stats.reload(); list.reload() }}>Atualizar</button>
      </div>
    </section>
  </div>
}

function Total({ label, value }: { label: string; value: number }) {
  return <div><dt>{label}</dt><dd>{value}</dd></div>
}
