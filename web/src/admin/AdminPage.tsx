import { useEffect, useState, type FormEvent } from 'react'
import { ApiRequestError } from '../api/client'
import MapPage from '../pages/MapPage'
import * as api from './api'
import type { Device, IssuedKey, Session } from './api'
import './admin.css'

export default function AdminPage() {
  const [session, setSession] = useState<Session | null>(null)
  const [tab, setTab] = useState<'fleet' | 'devices'>('fleet')
  if (!session) return <SignIn onLogin={setSession} />
  return <section className="admin-page">
    <div className="admin-heading"><div><h1>Operação</h1><p>{session.account.email} · {session.account.role === 'admin' ? 'Administrador' : 'Operador'}</p></div><button onClick={() => { setSession(null); setTab('fleet') }}>Terminar sessão</button></div>
    <nav className="admin-tabs" aria-label="Áreas de operação">
      <button aria-pressed={tab === 'fleet'} onClick={() => setTab('fleet')}>Frota</button>
      {session.account.role === 'admin' && <button aria-pressed={tab === 'devices'} onClick={() => setTab('devices')}>Dispositivos e chaves</button>}
    </nav>
    {tab === 'fleet' ? <div className="admin-map"><MapPage /></div> : <Devices key={session.token} session={session} onExpired={() => setSession(null)} />}
  </section>
}

function SignIn({ onLogin }: { onLogin: (session: Session) => void }) {
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  async function submit(event: FormEvent) {
    event.preventDefault(); setBusy(true); setError('')
    try { onLogin(await api.login(email, password)) } catch (e) { setError(e instanceof ApiRequestError && e.status === 401 ? 'Email ou palavra-passe inválidos.' : api.errorMessage(e)) }
    finally { setBusy(false); setPassword('') }
  }
  return <section className="admin-page"><form className="admin-login" onSubmit={submit}>
    <h1>Entrar na operação</h1><p>Acesso reservado a operadores e administradores.</p>
    <label>Email<input type="email" autoComplete="username" required value={email} onChange={e => setEmail(e.target.value)} /></label>
    <label>Palavra-passe<input type="password" autoComplete="current-password" required value={password} onChange={e => setPassword(e.target.value)} /></label>
    {error && <p role="alert">{error}</p>}<button disabled={busy}>{busy ? 'A entrar…' : 'Entrar'}</button>
  </form></section>
}

function Devices({ session, onExpired }: { session: Session; onExpired: () => void }) {
  const [items, setItems] = useState<Device[]>([])
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState('')
  const [issued, setIssued] = useState<(IssuedKey & { device: string }) | null>(null)
  const [id, setId] = useState('')
  const [name, setName] = useState('')
  const [kind, setKind] = useState<Device['device_type']>('bus')
  const token = session.token
  useEffect(() => {
    let cancelled = false
    api.devices(token).then(result => { if (!cancelled) setItems(result) }).catch(e => { if (!cancelled) setError(api.errorMessage(e)) }).finally(() => { if (!cancelled) setBusy(false) })
    return () => { cancelled = true }
  }, [token])
  async function run(action: () => Promise<unknown>) {
    setBusy(true); setError('')
    try { await action(); setItems(await api.devices(token)) }
    catch (e) { if (e instanceof ApiRequestError && e.status === 401) { onExpired(); return }; setError(api.errorMessage(e)) }
    finally { setBusy(false) }
  }
  function create(event: FormEvent) {
    event.preventDefault()
    void run(async () => { await api.register(token, id, name, kind); setId(''); setName('') })
  }
  return <div className="admin-devices">
    <div className="admin-heading"><div><h2>Dispositivos e chaves</h2><p>Registe autocarros e validadores. As chaves completas são mostradas apenas na emissão.</p></div><button disabled={busy} onClick={() => void run(async () => {})}>Atualizar lista</button></div>
    {error && <p role="alert">{error}</p>}{busy && <p role="status">A processar…</p>}
    {issued && <section className="issued-key" aria-label="Nova chave"><h3>Chave de {issued.device}</h3><p>Guarde esta chave num local seguro antes de fechar.</p><code>{issued.key}</code><button onClick={() => setIssued(null)}>Já guardei — ocultar chave</button></section>}
    <form className="device-form" onSubmit={create}>
      <h3>Registar dispositivo</h3>
      <label>Identificador<input required pattern="[a-z0-9][a-z0-9-]{1,62}" maxLength={63} value={id} onChange={e => setId(e.target.value)} placeholder="bus-04" /></label>
      <label>Nome<input required maxLength={120} value={name} onChange={e => setName(e.target.value)} /></label>
      <label>Tipo<select value={kind} onChange={e => setKind(e.target.value as Device['device_type'])}><option value="bus">Autocarro</option><option value="validator">Validador</option></select></label>
      <button disabled={busy}>Registar dispositivo</button>
    </form>
    <div className="device-list" aria-busy={busy}>{!busy && items.length === 0 && <p>Sem dispositivos registados.</p>}{items.map(device => <article className="device-card" key={device.id}>
      <div className="admin-heading"><div><h3>{device.name}</h3><p><code>{device.id}</code> · {device.device_type === 'bus' ? 'Autocarro' : 'Validador'} · {device.disabled ? 'Desativado' : 'Ativo'}</p></div>
        {!device.disabled && <div className="device-actions"><button disabled={busy || issued !== null} onClick={() => void run(async () => { const key = await api.issue(token, device.id); setIssued({ ...key, device: device.id }) })}>Emitir chave</button><button disabled={busy} onClick={() => { if (window.confirm(`Desativar ${device.id}? Todas as suas chaves deixarão de permitir acesso.`)) void run(() => api.disable(token, device.id)) }}>Desativar dispositivo</button></div>}
      </div>
      <ul>{device.keys.map(key => <li key={key.key_id}><span><code>{key.key_hint}</code> · emitida em {api.localTime(key.created_at)} · {key.revoked_at ? `revogada em ${api.localTime(key.revoked_at)}` : device.disabled ? 'sem acesso: dispositivo desativado' : 'ativa'}</span>{!device.disabled && !key.revoked_at && <button disabled={busy} onClick={() => { if (window.confirm(`Revogar a chave ${key.key_hint}?`)) void run(() => api.revoke(token, key.key_id)) }}>Revogar chave</button>}</li>)}</ul>
    </article>)}</div>
  </div>
}
