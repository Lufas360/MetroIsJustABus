import { Link, Navigate } from 'react-router-dom'
import { useAuth } from '../auth/context'

const roles = { passenger: 'Passageiro', operator: 'Operador', admin: 'Administrador' }
export default function AccountPage() {
  const { state, error, retry, logout } = useAuth()
  if (state.status === 'anonymous') return <Navigate to="/login" replace />
  return <section className="auth-page" aria-labelledby="account-title">
    <h1 id="account-title">A minha conta</h1>
    {state.status === 'restoring' ? <p role="status">A confirmar a sessão…</p>
      : state.status === 'unavailable' ? <>
        <p role="alert" className="error">{error}</p>
        <button type="button" onClick={retry}>Tentar novamente</button>
      </> : <>
        <div className="account-identity">
          <span className="account-initial" aria-hidden="true">{Array.from(state.user.email)[0]?.toLocaleUpperCase('pt-PT')}</span>
          <dl><dt>Email</dt><dd>{state.user.email}</dd><dt>Tipo de conta</dt><dd>{roles[state.user.role]}</dd></dl>
        </div>
        <div className="auth-actions account-links">
          {state.user.role === 'passenger' && <Link to="/tickets">Ver bilhetes</Link>}
          {state.user.role !== 'passenger' && <Link to="/admin">Abrir área de operação</Link>}
          {state.user.role === 'passenger' && <Link to="/notifications">Notificações</Link>}
          <Link to="/journeys">Planear viagem</Link>
        </div>
      </>}
    <button type="button" className="auth-sign-out" onClick={logout}>Terminar sessão</button>
  </section>
}
