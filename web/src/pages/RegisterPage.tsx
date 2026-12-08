import { useEffect, useRef, useState, type SubmitEvent } from 'react'
import { Link, Navigate, useLocation, useNavigate } from 'react-router-dom'
import { authApi, AuthRequestError } from '../api/auth'
import { useAuth } from '../auth/context'
import { useRetryAfter } from '../auth/useRetryAfter'

function feedback(error: unknown) {
  if (error instanceof AuthRequestError) {
    if (error.status === 409) return 'Este email já está registado. Podes iniciar sessão.'
    if (error.code === 'weak_password') {
      if (error.passwordRule === 'length') return 'A palavra-passe deve ter entre 10 e 128 caracteres.'
      if (error.passwordRule === 'same_as_email') return 'A palavra-passe não pode ser o teu email nem a parte antes do @.'
      if (error.passwordRule === 'common') return 'Esta palavra-passe é demasiado comum. Escolhe outra.'
      return 'A palavra-passe não cumpre as regras. Escolhe uma palavra-passe menos previsível, entre 10 e 128 caracteres.'
    }
    if (error.status === 422) return 'Verifica os dados introduzidos, incluindo o email.'
    if (error.status === 429) return 'Demasiadas tentativas. Aguarda antes de tentar novamente.'
  }
  return 'Não foi possível confirmar a criação da conta. Podes tentar iniciar sessão para verificar se foi criada.'
}

export default function RegisterPage() {
  const { state, error: sessionError, retry, logout, clearError } = useAuth()
  const navigate = useNavigate()
  const destination = useLocation().state?.returnTo
  const returnTo = destination === '/tickets' || destination === '/notifications' ? destination : '/account'
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [confirmation, setConfirmation] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [blockedUntil, setBlockedUntil] = useState(0)
  const active = useRef(false)
  const pending = useRef<AbortController | null>(null)
  const wait = useRetryAfter(blockedUntil)
  useEffect(() => {
    active.current = true
    return () => { active.current = false; pending.current?.abort() }
  }, [])
  if (state.status === 'authenticated') return <Navigate to={returnTo} replace />
  async function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault()
    if (pending.current || blockedUntil > Date.now() || !event.currentTarget.checkValidity()) return
    const length = [...password].length
    if (length < 10 || length > 128) { setError('A palavra-passe deve ter entre 10 e 128 caracteres.'); return }
    if (password !== confirmation) { setError('As palavras-passe não coincidem.'); return }
    const controller = new AbortController()
    pending.current = controller
    setBusy(true)
    setError(null)
    const submittedPassword = password
    setPassword('')
    setConfirmation('')
    try {
      const account = await authApi.register(email, submittedPassword, controller.signal)
      if (!active.current) return
      clearError()
      navigate('/login', { replace: true, state: { registered: true, email: account.email, returnTo } })
    } catch (failure) {
      if (!active.current) return
      setError(feedback(failure))
      if (failure instanceof AuthRequestError && failure.status === 429 && failure.retryAfterSeconds != null) setBlockedUntil(Date.now() + failure.retryAfterSeconds * 1000)
    } finally {
      if (active.current) { pending.current = null; setBusy(false) }
    }
  }
  return <section className="auth-page" aria-labelledby="register-title">
    <h1 id="register-title">Criar conta</h1>
    <p>Regista uma conta de passageiro com o teu email.</p>
    {state.status === 'restoring' ? <p role="status">A confirmar a sessão…</p>
      : state.status === 'unavailable' ? <>
        <p role="alert" className="error">{sessionError}</p>
        <div className="auth-actions"><button onClick={retry}>Tentar novamente</button><button onClick={logout}>Usar outra conta</button></div>
      </> : <>
        {error && <p role="alert" className="error">{error}</p>}
        <form onSubmit={submit} aria-busy={busy}>
          <label htmlFor="register-email">Email</label>
          <input id="register-email" name="email" type="email" autoComplete="username" required value={email} onChange={(event) => setEmail(event.target.value)} disabled={busy} />
          <label htmlFor="register-password">Palavra-passe</label>
          <input id="register-password" name="password" type="password" autoComplete="new-password" aria-describedby="register-rules" required value={password} onChange={(event) => setPassword(event.target.value)} disabled={busy} />
          <p id="register-rules" className="board-help">Entre 10 e 128 caracteres. Não uses o teu email nem uma palavra-passe muito comum.</p>
          <label htmlFor="register-confirmation">Confirmar palavra-passe</label>
          <input id="register-confirmation" name="confirmation" type="password" autoComplete="new-password" required value={confirmation} onChange={(event) => setConfirmation(event.target.value)} disabled={busy} />
          <button type="submit" disabled={busy || wait > 0}>{busy ? 'A criar conta…' : 'Criar conta'}</button>
          {wait > 0 && <p role="status">Podes tentar novamente dentro de {wait} s.</p>}
        </form>
      </>}
    <p>Já tens conta? <Link to="/login" state={{ email, returnTo }} onClick={clearError}>Iniciar sessão</Link></p>
  </section>
}
