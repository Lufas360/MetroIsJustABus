import type { AuditFilters as Filters } from './api'
import { eventKinds } from './api'

const eventLabels: Record<typeof eventKinds[number], string> = {
  sign_in: 'Início de sessão',
  sign_in_failed: 'Início de sessão falhado',
  sign_in_throttled: 'Limite de tentativas atingido',
  password_changed: 'Palavra-passe alterada',
  account_created: 'Conta criada',
  account_disabled: 'Conta desativada',
  staff_password_set: 'Palavra-passe de funcionário definida',
  device_registered: 'Dispositivo registado',
  device_disabled: 'Dispositivo desativado',
  device_key_issued: 'Chave de dispositivo emitida',
  device_key_revoked: 'Chave de dispositivo revogada',
  disruption_created: 'Perturbação criada',
  disruption_edited: 'Perturbação editada',
  disruption_closed: 'Perturbação encerrada',
  disruption_dismissed: 'Perturbação descartada',
  network_item_created: 'Elemento da rede criado',
  network_item_edited: 'Elemento da rede editado',
  network_item_retired: 'Elemento da rede retirado',
  bus_capacity_changed: 'Lotação de autocarro alterada',
  ticket_type_created: 'Tipo de bilhete criado',
  ticket_type_edited: 'Tipo de bilhete editado',
  ticket_voided: 'Bilhete anulado',
}

export function eventLabel(kind: string) {
  return Object.hasOwn(eventLabels, kind) ? eventLabels[kind as keyof typeof eventLabels] : kind
}

export default function AuditFilters({ draft, onChange, onApply, onClear, onRefresh, loading, dirty }: {
  draft: Filters
  onChange: (filters: Filters) => void
  onApply: () => void
  onClear: () => void
  onRefresh: () => void
  loading: boolean
  dirty: boolean
}) {
  return <form className="audit-filters" onSubmit={event => {
    event.preventDefault()
    onApply()
  }}>
    <label>Identificador do autor
      <input value={draft.actor} autoComplete="off" onChange={event => onChange({ ...draft, actor: event.target.value })} />
    </label>
    <label>Identificador do alvo
      <input value={draft.subject} autoComplete="off" onChange={event => onChange({ ...draft, subject: event.target.value })} />
    </label>
    <label>Tipo de evento
      <select value={draft.kind} onChange={event => onChange({ ...draft, kind: event.target.value as Filters['kind'] })}>
        <option value="">Todos os tipos</option>
        {eventKinds.map(kind => <option key={kind} value={kind}>{eventLabel(kind)}</option>)}
      </select>
    </label>
    <label>Desde (inclusive)
      <input value={draft.from} autoComplete="off" placeholder="2026-10-25T01:00:00+01:00"
        aria-describedby="audit-time-format" onChange={event => onChange({ ...draft, from: event.target.value })} />
    </label>
    <label>Até (exclusive)
      <input value={draft.to} autoComplete="off" placeholder="2026-10-25T02:00:00+00:00"
        aria-describedby="audit-time-format" onChange={event => onChange({ ...draft, to: event.target.value })} />
    </label>
    <p id="audit-time-format">Introduza as datas em RFC 3339 com desvio UTC (por exemplo, +01:00 ou Z).</p>
    <div className="audit-actions">
      <button className="audit-primary">Aplicar filtros</button>
      <button type="button" onClick={onClear}>Limpar filtros</button>
      <button type="button" onClick={onRefresh} disabled={loading}>Atualizar resultados</button>
      {dirty && <span>Há filtros por aplicar.</span>}
    </div>
  </form>
}
