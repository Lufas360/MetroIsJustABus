import { useEffect, useRef, useState, type FormEvent } from 'react'
import type { AdminRequest } from '../api'
import { lisbonTime } from '../lisbon'
import { readErrorText, useAdminRead } from '../useAdminRead'
import {
  TYPES, changeError, createType, editType, eurosInput, parseEuros, search, voidTicket,
  type Ticket, type TicketKind, type TicketList, type TicketType,
} from './api'
import '../data.css'

const kindText: Record<TicketKind, string> = {
  single_ride: 'Viagem simples', pass_days: 'Passe de dias', pass_monthly: 'Passe mensal',
}
const PRICE_HELP = 'Indique o preço em euros, por exemplo 1,50.'

// FR-38: ticket types and prices, ticket lookup and voiding, for operators and administrators.
export default function TicketsPage({ request }: { request: AdminRequest }) {
  return <div>
    <h2>Bilhetes e preços</h2>
    <TicketTypes request={request} />
    <TicketLookup request={request} />
  </div>
}

/** Runs one change at a time and keeps its failure text. */
function useChange() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const running = useRef(false)
  async function run(change: () => Promise<void>) {
    if (running.current) return
    running.current = true
    setBusy(true)
    setError('')
    try {
      await change()
    } catch (failure) {
      setError(changeError(failure))
    } finally {
      running.current = false
      setBusy(false)
    }
  }
  return { busy, error, setError, run }
}

function TicketTypes({ request }: { request: AdminRequest }) {
  const { data, error, loading, reload } = useAdminRead<TicketType[]>(request, TYPES)
  const [editing, setEditing] = useState<string | null>(null)
  const edited = data?.find(type => type.id === editing)
  return <section aria-label="Tipos de bilhete" aria-busy={loading}>
    <p>Um novo preço aplica-se às compras e renovações seguintes. As compras já feitas não mudam.</p>
    {error !== undefined && <p role="alert">{readErrorText(error)}</p>}
    {loading && <p role="status">A carregar…</p>}
    {data && <div className="data-table"><table>
      <caption>Tipos de bilhete</caption>
      <thead><tr><th>Nome</th><th>Identificador</th><th>Tipo</th><th className="number">Preço</th><th>Estado</th><th>Ações</th></tr></thead>
      <tbody>{data.map(type => <tr key={type.id}>
        <td>{type.name}</td>
        <td><code>{type.id}</code></td>
        <td>{kindText[type.kind]}{type.period_days !== null && ` (${type.period_days})`}</td>
        <td className="number">{eurosInput(type.price_cents)} €</td>
        <td>{type.active ? 'À venda' : 'Fora de venda'}</td>
        <td><button aria-label={`Editar ${type.name}`} onClick={() => setEditing(type.id)}>Editar</button></td>
      </tr>)}</tbody>
    </table></div>}
    <div className="data-actions"><button disabled={loading} onClick={reload}>Atualizar tipos</button></div>
    {edited && <EditType key={edited.id} type={edited} request={request}
      onClose={() => setEditing(null)} onSaved={() => { setEditing(null); reload() }} />}
    {data && <CreateType request={request} onSaved={reload} />}
  </section>
}

function EditType({ type, request, onClose, onSaved }: {
  type: TicketType
  request: AdminRequest
  onClose: () => void
  onSaved: () => void
}) {
  const [name, setName] = useState(type.name)
  const [price, setPrice] = useState(eurosInput(type.price_cents))
  const [active, setActive] = useState(type.active)
  const { busy, error, setError, run } = useChange()
  return <form className="data-filters" aria-label={`Editar ${type.name}`} onSubmit={event => {
    event.preventDefault()
    const cents = parseEuros(price)
    if (cents === null) return setError(PRICE_HELP)
    void run(async () => {
      await editType(request, type.id, { name, price_cents: cents, active })
      onSaved()
    })
  }}>
    <h3>Editar {type.name}</h3>
    <label>Nome<input required maxLength={100} value={name} onChange={event => setName(event.target.value)} /></label>
    <label>Preço (€)<input required inputMode="decimal" value={price} onChange={event => setPrice(event.target.value)} /></label>
    <label>Estado
      <select value={active ? 'on' : 'off'} onChange={event => setActive(event.target.value === 'on')}>
        <option value="on">À venda</option><option value="off">Fora de venda</option>
      </select>
    </label>
    <button disabled={busy}>Guardar alterações</button>
    <button type="button" disabled={busy} onClick={onClose}>Cancelar</button>
    {error && <p role="alert">{error}</p>}
  </form>
}

function CreateType({ request, onSaved }: { request: AdminRequest; onSaved: () => void }) {
  const empty = { id: '', name: '', price: '', kind: 'single_ride' as TicketKind, days: '' }
  const [draft, setDraft] = useState(empty)
  const { busy, error, setError, run } = useChange()
  return <details>
    <summary>Criar tipo de bilhete</summary>
    <form className="data-filters" aria-label="Criar tipo de bilhete" onSubmit={event => {
      event.preventDefault()
      const cents = parseEuros(draft.price)
      if (cents === null) return setError(PRICE_HELP)
      void run(async () => {
        await createType(request, {
          id: draft.id, name: draft.name, price_cents: cents, kind: draft.kind,
          ...(draft.kind === 'pass_days' ? { period_days: Number(draft.days) } : {}),
        })
        setDraft(empty)
        onSaved()
      })
    }}>
      <p>O tipo fica logo à venda. O identificador e a duração não podem ser alterados depois.</p>
      <label>Identificador<input required pattern="[a-z0-9][a-z0-9\-]{1,62}" maxLength={63} placeholder="7-day-pass" value={draft.id}
        onChange={event => setDraft({ ...draft, id: event.target.value })} /></label>
      <label>Nome<input required maxLength={100} value={draft.name} onChange={event => setDraft({ ...draft, name: event.target.value })} /></label>
      <label>Preço (€)<input required inputMode="decimal" value={draft.price} onChange={event => setDraft({ ...draft, price: event.target.value })} /></label>
      <label>Tipo
        <select value={draft.kind} onChange={event => setDraft({ ...draft, kind: event.target.value as TicketKind })}>
          {Object.entries(kindText).map(([kind, text]) => <option key={kind} value={kind}>{text}</option>)}
        </select>
      </label>
      {draft.kind === 'pass_days' && <label>Dias de validade<input type="number" required min={1} max={3650} step={1} value={draft.days}
        onChange={event => setDraft({ ...draft, days: event.target.value })} /></label>}
      <button disabled={busy}>Criar tipo</button>
      {error && <p role="alert">{error}</p>}
    </form>
  </details>
}

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i

function TicketLookup({ request }: { request: AdminRequest }) {
  const [text, setText] = useState('')
  const [result, setResult] = useState<TicketList | null>(null)
  const [searching, setSearching] = useState(false)
  const [failure, setFailure] = useState('')
  const pending = useRef<AbortController | null>(null)
  const { busy, error, run } = useChange()
  useEffect(() => () => pending.current?.abort(), [])

  async function submit(event: FormEvent) {
    event.preventDefault()
    const value = text.trim()
    const isId = UUID.test(value)
    setFailure('')
    setResult(null)
    pending.current?.abort()
    if (!isId && !value.includes('@')) {
      setSearching(false)
      setFailure('Indique o identificador completo do bilhete ou o email do passageiro.')
      return
    }
    const controller = new AbortController()
    pending.current = controller
    setSearching(true)
    try {
      const found = await search(request, isId ? { ticket_id: value } : { email: value }, controller.signal)
      if (!controller.signal.aborted) setResult(found)
    } catch (error) {
      if (!controller.signal.aborted) setFailure(readErrorText(error))
    } finally {
      if (!controller.signal.aborted) setSearching(false)
    }
  }

  function confirmVoid(ticket: Ticket) {
    const renewal = ticket.renewing ? ' A renovação automática também termina.' : ''
    if (!window.confirm(`Anular o bilhete ${ticket.ticket_id}? Deixa de ser aceite, não há reembolso e não pode ser desfeito.${renewal}`)) return
    void run(async () => {
      const voided = await voidTicket(request, ticket.ticket_id)
      setResult(list => list && { ...list, items: list.items.map(item => item.ticket_id === voided.ticket_id ? voided : item) })
    })
  }

  return <section aria-label="Procurar bilhetes" aria-busy={searching || busy}>
    <form className="data-filters" onSubmit={event => void submit(event)}>
      <h3>Procurar bilhetes</h3>
      <label>Identificador do bilhete ou email<input required autoComplete="off" value={text} onChange={event => setText(event.target.value)} /></label>
      <button>Procurar</button>
    </form>
    {(failure || error) && <p role="alert">{failure || error}</p>}
    {searching && <p role="status">A procurar…</p>}
    {result?.items.length === 0 && <p>Nenhum bilhete encontrado.</p>}
    {result && result.items.length > 0 && <div className="data-table"><table>
      <caption>Bilhetes encontrados, do mais recente para o mais antigo</caption>
      <thead><tr><th>Bilhete</th><th>Tipo</th><th>Emitido</th><th>Primeira validação</th><th>Válido até</th><th>Estado</th><th>Ações</th></tr></thead>
      <tbody>{result.items.map(ticket => <tr key={ticket.ticket_id}>
        <td><code>{ticket.ticket_id}</code></td>
        <td>{ticket.ticket_type_id}</td>
        <td>{lisbonTime(ticket.issued_at)}</td>
        <td>{ticket.first_validated_at ? lisbonTime(ticket.first_validated_at) : '—'}</td>
        <td>{ticket.valid_until ? lisbonTime(ticket.valid_until) : '—'}{ticket.renewing && ' (renova)'}</td>
        <td>{ticket.voided_at ? `Anulado em ${lisbonTime(ticket.voided_at)}` : 'Não anulado'}</td>
        <td>{!ticket.voided_at && <button disabled={busy} aria-label={`Anular ${ticket.ticket_id}`} onClick={() => confirmVoid(ticket)}>Anular</button>}</td>
      </tr>)}</tbody>
    </table></div>}
    {result?.more && <p>São mostrados os 100 bilhetes mais recentes. Procure os anteriores pelo identificador.</p>}
  </section>
}
