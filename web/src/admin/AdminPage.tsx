import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ComponentType, type FormEvent } from 'react'
import { NavLink, Route, Routes } from 'react-router-dom'
import PasswordVisibility from '../components/PasswordVisibility'
import ValidatorPage from '../validator/ValidatorPage'
import MapPage from '../pages/MapPage'
import { AdminApiError, createAdminRequest, login, type AdminRequest, type Session } from './api'
import DevicesPage from './devices/DevicesPage'
import type { IssuedDeviceKey } from './devices/api'
import './admin.css'

export interface AdminSection {
  path: string
  label: string
  minimumRole: 'staff' | 'admin'
  Page: ComponentType<{ request: AdminRequest }>
}

export default function AdminPage({ sections }: { sections: AdminSection[] }) {
  const [session, setSession] = useState<Session | null>(null)
  const [expired, setExpired] = useState(false)
  const endSession = useCallback((wasExpired: boolean) => {
    setExpired(wasExpired)
    setSession(null)
  }, [])
  if (!session) return <SignIn expired={expired} onLogin={setSession} />
  return <StaffShell session={session} sections={sections} onEnd={endSession} />
}

function StaffShell({ session, sections, onEnd }: {
  session: Session
  sections: AdminSection[]
  onEnd: (expired: boolean) => void
}) {
  const [issued, setIssued] = useState<IssuedDeviceKey | null>(null)
  const active = useRef<AbortController | null>(null)
  const isAdmin = session.account.role === 'admin'
  const routes: AdminSection[] = [
    { path: '', label: 'Frota', minimumRole: 'staff', Page: Fleet },
    ...sections,
    { path: 'validator', label: 'Validador', minimumRole: 'staff', Page: ValidatorPage },
  ]
  const request = useMemo<AdminRequest>(() => (path, options) => {
    const controller = active.current
    if (!controller) return Promise.reject(new DOMException('Session ended', 'AbortError'))
    return createAdminRequest(session, controller.signal, () => {
      controller.abort()
      onEnd(true)
    })(path, options)
  }, [session, onEnd])

  useLayoutEffect(() => {
    const controller = new AbortController()
    active.current = controller
    const expire = () => {
      controller.abort()
      onEnd(true)
    }
    const check = () => { if (Date.now() >= session.expiresAt) expire() }
    const timer = window.setTimeout(expire, Math.max(0, session.expiresAt - Date.now()))
    document.addEventListener('visibilitychange', check)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', check)
      controller.abort()
      active.current = null
    }
  }, [session, onEnd])

  return <section className="admin-page">
    <div className="admin-heading">
      <div><h1>Operação</h1><p>{session.account.email} · {isAdmin ? 'Administrador' : 'Operador'}</p></div>
      <button onClick={() => { active.current?.abort(); onEnd(false) }}>Terminar sessão</button>
    </div>
    <nav className="admin-tabs" aria-label="Áreas de operação">
      {routes.filter(route => route.minimumRole === 'staff' || isAdmin).map(({ path, label }) =>
        <NavLink key={path} to={path ? `/admin/${path}` : '/admin'} end>{label}</NavLink>)}
      {isAdmin && <NavLink to="/admin/devices" end>Dispositivos e chaves</NavLink>}
    </nav>
    <Routes>
      {routes.map(({ path, minimumRole, Page }) => {
        const element = minimumRole === 'admin' && !isAdmin ? <AccessDenied /> : <Page request={request} />
        return path ? <Route key={path} path={path} element={element} /> : <Route key={path} index element={element} />
      })}
      <Route path="devices" element={isAdmin ? <DevicesPage request={request} issued={issued} setIssued={setIssued} /> : <AccessDenied />} />
      <Route path="*" element={<p>Página de operação não encontrada.</p>} />
    </Routes>
  </section>
}

function Fleet() {
  return <div className="admin-map"><MapPage /></div>
}

function AccessDenied() {
  return <p role="alert">A sua conta não tem permissão para aceder a esta área.</p>
}

function SignIn({ expired, onLogin }: { expired: boolean; onLogin: (session: Session) => void }) {
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [visible, setVisible] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const pending = useRef<AbortController | null>(null)
  useEffect(() => () => pending.current?.abort(), [])

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (pending.current) return
    const controller = new AbortController()
    pending.current = controller
    setBusy(true)
    setVisible(false)
    setError('')
    try {
      const session = await login(email, password, controller.signal)
      if (!controller.signal.aborted) onLogin(session)
    } catch (error) {
      if (controller.signal.aborted) return
      if (error instanceof AdminApiError && error.status === 401) {
        setError('Email ou palavra-passe inválidos.')
      } else if (error instanceof AdminApiError && error.status === 403) {
        setError('A sua conta não tem permissão para aceder à operação.')
      } else if (error instanceof AdminApiError && error.status === 429) {
        setError('Demasiadas tentativas. Aguarde antes de voltar a entrar.')
      } else {
        setError('Não foi possível iniciar sessão. Tente novamente.')
      }
    } finally {
      if (!controller.signal.aborted) {
        pending.current = null
        setBusy(false)
        setPassword('')
      }
    }
  }

  return <section className="admin-page"><form className="admin-login" onSubmit={submit}>
    <h1>Entrar na operação</h1>
    <p>Acesso reservado a operadores e administradores.</p>
    <label>Email<input type="email" autoComplete="username" required value={email} onChange={event => setEmail(event.target.value)} /></label>
    <label htmlFor="admin-password">Palavra-passe</label>
    <div className="auth-password-field">
      <input id="admin-password" type={visible ? 'text' : 'password'} autoComplete="current-password"
        required value={password} onChange={event => setPassword(event.target.value)} />
      <PasswordVisibility inputId="admin-password" visible={visible} disabled={busy} onToggle={() => setVisible(!visible)} />
    </div>
    {(error || expired) && <p role="alert">{error || 'A sessão expirou. Entre novamente.'}</p>}
    <button disabled={busy}>{busy ? 'A entrar…' : 'Entrar'}</button>
  </form></section>
}
