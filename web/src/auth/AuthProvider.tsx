import { inboxCacheKey } from '../api/inbox'
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { authApi, AuthRequestError } from '../api/auth'
import { AuthContext, type AuthState } from './context'

const STORAGE_KEY = 'metro.passenger.session.v1'
interface Session { token: string; expiresAt: number }
function discardStored() { try { sessionStorage.removeItem(STORAGE_KEY); sessionStorage.removeItem(inboxCacheKey) } catch { /* Storage can be unavailable. */ } }
function readStored(): { session: Session | null; expired: boolean } {
  try {
    const raw = sessionStorage.getItem(STORAGE_KEY)
    if (!raw) return { session: null, expired: false }
    const saved = JSON.parse(raw) as Session
    if (typeof saved.token !== 'string' || !saved.token || !Number.isFinite(saved.expiresAt)) throw new Error('invalid session')
    if (saved.expiresAt <= Date.now()) { discardStored(); return { session: null, expired: true } }
    return { session: saved, expired: false }
  } catch { discardStored(); return { session: null, expired: false } }
}
function message(error: unknown) {
  if (error instanceof AuthRequestError) {
    if (error.status === 401) return 'Email ou palavra-passe incorretos.'
    if (error.status === 422) return 'Verifica o email e a palavra-passe introduzidos.'
    if (error.status === 429) return 'Demasiadas tentativas. Aguarda antes de tentar novamente.'
    if (error.kind === 'timeout') return 'O pedido demorou demasiado. Tenta novamente.'
  }
  return 'Não foi possível iniciar sessão. Tenta novamente.'
}

export default function AuthProvider({ children }: { children: ReactNode }) {
  const [initial] = useState(readStored)
  const session = useRef(initial.session)
  const [state, setState] = useState<AuthState>({ status: initial.session ? 'restoring' : 'anonymous' })
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(initial.expired ? 'A sessão terminou. Inicia sessão novamente.' : null)
  const [blockedUntil, setBlockedUntil] = useState(0)
  const block = useRef(0)
  const generation = useRef(0)
  const request = useRef<AbortController | null>(null)
  const submitting = useRef(false)
  const cancelRequests = useCallback(() => { ++generation.current; request.current?.abort() }, [])
  const begin = useCallback(() => {
    request.current?.abort()
    const controller = new AbortController()
    request.current = controller
    return { controller, id: ++generation.current }
  }, [])
  const clear = useCallback((expired = false) => {
    ++generation.current
    request.current?.abort()
    request.current = null
    submitting.current = false
    session.current = null
    discardStored()
    setBusy(false)
    setState({ status: 'anonymous' })
    setError(expired ? 'A sessão terminou. Inicia sessão novamente.' : null)
  }, [])
  const restore = useCallback(async () => {
    const saved = session.current
    if (!saved) return
    if (saved.expiresAt <= Date.now()) { clear(true); return }
    const { controller, id } = begin()
    setState({ status: 'restoring' })
    setError(null)
    try {
      const user = await authApi.me(saved.token, controller.signal)
      if (generation.current !== id) return
      if (saved.expiresAt <= Date.now()) { clear(true); return }
      setState({ status: 'authenticated', user, token: saved.token })
    } catch (failure) {
      if (generation.current !== id) return
      if (failure instanceof AuthRequestError && failure.status === 401) clear(true)
      else { setState({ status: 'unavailable' }); setError('Não foi possível confirmar a sessão. Tenta novamente.') }
    }
  }, [begin, clear])
  useEffect(() => {
    let active = true
    void Promise.resolve().then(() => { if (active) void restore() })
    return () => { active = false; cancelRequests() }
  }, [restore, cancelRequests])
  useEffect(() => {
    const saved = session.current
    if (!saved) return
    const expire = () => { if (session.current && session.current.expiresAt <= Date.now()) clear(true) }
    const timer = setTimeout(expire, Math.min(Math.max(0, saved.expiresAt - Date.now()), 2147483647))
    window.addEventListener('focus', expire)
    document.addEventListener('visibilitychange', expire)
    return () => { clearTimeout(timer); window.removeEventListener('focus', expire); document.removeEventListener('visibilitychange', expire) }
  }, [state, clear])

  const login = useCallback(async (email: string, password: string) => {
    if (submitting.current || block.current > Date.now()) return false
    submitting.current = true
    const { controller, id } = begin()
    session.current = null
    discardStored()
    setBusy(true)
    setState({ status: 'anonymous' })
    setError(null)
    const started = Date.now()
    try {
      const answer = await authApi.login(email.trim(), password, controller.signal)
      if (generation.current !== id) return false
      const expiresAt = started + answer.expires_in * 1000
      const user = await authApi.me(answer.access_token, controller.signal)
      if (generation.current !== id) return false
      if (expiresAt <= Date.now()) { clear(true); return false }
      const saved = { token: answer.access_token, expiresAt }
      session.current = saved
      try { sessionStorage.setItem(STORAGE_KEY, JSON.stringify(saved)) } catch { /* Keep this session in memory. */ }
      setState({ status: 'authenticated', user, token: saved.token })
      return true
    } catch (failure) {
      if (generation.current !== id) return false
      if (failure instanceof AuthRequestError && failure.status === 429 && failure.retryAfterSeconds != null) {
        block.current = Date.now() + failure.retryAfterSeconds * 1000
        setBlockedUntil(block.current)
      }
      setError(message(failure))
      return false
    } finally {
      if (generation.current === id) { submitting.current = false; setBusy(false) }
    }
  }, [begin, clear])
  const logout = useCallback(() => clear(), [clear])
  return <AuthContext.Provider value={{ state, busy, error, blockedUntil, login, logout, retry: () => { void restore() }, clearError: () => setError(null) }}>{children}</AuthContext.Provider>
}
