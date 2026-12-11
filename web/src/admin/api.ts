// FR-42/43: core verifies the account and authorizes every protected request.
export interface Account { id: string; email: string; role: 'passenger' | 'operator' | 'admin' }
export interface Session { token: string; account: Account; expiresAt: number }

export interface AdminRequestOptions {
  method?: string
  body?: unknown
  signal?: AbortSignal
  headers?: Readonly<Record<string, string>>
}
export type AdminRequest = <T>(path: string, options?: AdminRequestOptions) => Promise<T>

interface ErrorBody {
  error?: string
  message?: string
  [field: string]: unknown
}

export class AdminApiError extends Error {
  readonly code?: string
  readonly detail?: ErrorBody

  constructor(readonly status: number, readonly body?: ErrorBody) {
    super(typeof body?.message === 'string' ? body.message : `Request failed with ${status}`)
    this.name = 'AdminApiError'
    this.code = typeof body?.error === 'string' ? body.error : undefined
    this.detail = body
  }
}

function expired() {
  return new AdminApiError(401, { error: 'unauthenticated' })
}

export function createAdminRequest(
  session?: Pick<Session, 'token' | 'expiresAt'>,
  sessionSignal?: AbortSignal,
  onExpired?: () => void,
): AdminRequest {
  function checkSession() {
    sessionSignal?.throwIfAborted()
    if (session && Date.now() >= session.expiresAt) {
      onExpired?.()
      throw expired()
    }
  }

  return async <T>(path: string, options: AdminRequestOptions = {}): Promise<T> => {
    const url = new URL(path, window.location.origin)
    if (!path.startsWith('/api/v1/') || url.origin !== window.location.origin ||
        !url.pathname.startsWith('/api/v1/') || url.hash) {
      throw new TypeError('Expected a same-origin API v1 path')
    }
    options.signal?.throwIfAborted()
    checkSession()

    const headers = new Headers({ Accept: 'application/json' })
    if (session) headers.set('Authorization', `Bearer ${session.token}`)
    if (options.body !== undefined) headers.set('Content-Type', 'application/json')
    for (const [name, value] of Object.entries(options.headers ?? {})) {
      if (name.toLowerCase() === 'idempotency-key') headers.set(name, value)
    }
    const signals = [AbortSignal.timeout(15_000)]
    if (sessionSignal) signals.push(sessionSignal)
    if (options.signal) signals.push(options.signal)
    const signal = AbortSignal.any(signals)
    const response = await fetch(url.pathname + url.search, {
      method: options.method ?? 'GET',
      headers,
      body: options.body === undefined ? undefined : JSON.stringify(options.body),
      signal,
      cache: 'no-store',
      redirect: 'error',
    })

    // Expiry from a request leaving another page still applies to the same session.
    checkSession()
    if (response.status === 401 && session && onExpired) {
      onExpired()
      throw expired()
    }
    signal.throwIfAborted()
    if (!response.ok) {
      const body = await response.json().catch(() => undefined) as ErrorBody | undefined
      signal.throwIfAborted()
      checkSession()
      throw new AdminApiError(response.status, body)
    }
    if (response.status === 204) return undefined as T
    const body = await response.json() as T
    signal.throwIfAborted()
    checkSession()
    return body
  }
}

export async function login(email: string, password: string, signal?: AbortSignal): Promise<Session> {
  const started = Date.now()
  const auth = await createAdminRequest()<{ access_token: string; expires_in: number }>(
    '/api/v1/auth/login', { method: 'POST', body: { email, password }, signal },
  )
  if (!auth.access_token || !Number.isFinite(auth.expires_in) || auth.expires_in <= 0) {
    throw new Error('Invalid sign-in response')
  }
  const credentials = {
    token: auth.access_token,
    expiresAt: started + auth.expires_in * 1000,
  }
  const account = await createAdminRequest(credentials)<Account>('/api/v1/auth/me', { signal })
  if (account.role !== 'admin' && account.role !== 'operator') {
    throw new AdminApiError(403, { error: 'forbidden' })
  }
  return { ...credentials, account }
}
