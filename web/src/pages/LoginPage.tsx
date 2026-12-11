import { useState, type SubmitEvent } from 'react'
import { Link, Navigate, useLocation } from 'react-router-dom'
import PasswordVisibility from '../components/PasswordVisibility'
import { useAuth } from '../auth/context'
import { passengerReturnTo } from '../auth/returnTo'
import { useRetryAfter } from '../auth/useRetryAfter'

export default function LoginPage() {
  const { state, busy, error, blockedUntil, login, retry, logout } = useAuth()
  const location = useLocation()
  const registered = location.state as { registered?: boolean; email?: unknown; returnTo?: unknown } | null
  const destination = registered?.returnTo
  const returnTo = passengerReturnTo(destination)
  const [email, setEmail] = useState(() => typeof registered?.email === 'string' ? registered.email : '')
  const [notice, setNotice] = useState(registered?.registered === true)
  const [password, setPassword] = useState('')
  const [visible, setVisible] = useState(false)
  const wait = useRetryAfter(blockedUntil)
  if (state.status === 'authenticated') return <Navigate to={returnTo} replace />
  async function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault()
    if (busy || wait || !email.trim() || !password) return
    setNotice(false)
    const submittedPassword = password
    setPassword('')
    setVisible(false)
    await login(email, submittedPassword)
  }
  return <section className="auth-page" aria-labelledby="login-title">
    <h1 id="login-title">{returnTo === '/tickets' || returnTo.startsWith('/wallet') ? 'Aceder aos bilhetes' : 'Iniciar sessão'}</h1>
    <p>Entra com o email e a palavra-passe da tua conta.</p>
    {notice && <p role="status">Conta criada. Inicia sessão para continuar.</p>}
    {error && <p role="alert" className="error">{error}</p>}
    {state.status === 'restoring' ? <p role="status">A confirmar a sessão…</p>
      : state.status === 'unavailable' ? <div className="auth-actions">
        <button type="button" onClick={retry}>Tentar novamente</button>
        <button type="button" onClick={logout}>Usar outra conta</button>
      </div> : <form onSubmit={submit} aria-busy={busy}>
        <label htmlFor="login-email">Email</label>
        <input id="login-email" name="email" type="email" autoComplete="username" required value={email} onChange={(event) => setEmail(event.target.value)} disabled={busy} />
        <label htmlFor="login-password">Palavra-passe</label>
        <div className="auth-password-field">
          <input id="login-password" name="password" type={visible ? 'text' : 'password'} autoComplete="current-password" required value={password} onChange={(event) => setPassword(event.target.value)} disabled={busy} />
          <PasswordVisibility inputId="login-password" disabled={busy} visible={visible} onToggle={() => setVisible(!visible)} />
        </div>
        <button type="submit" disabled={busy || wait > 0}>{busy ? 'A entrar…' : 'Entrar'}</button>
        {wait > 0 && <p role="status">Podes tentar novamente dentro de {wait} s.</p>}
      </form>}
    {state.status === 'anonymous' && <p>Ainda não tens conta? <Link to="/register" state={{ returnTo }}>Criar conta</Link></p>}
  </section>
}
