import type { AccountProfile, LoginAnswer } from './types'

export class AuthRequestError extends Error {
  constructor(readonly kind: 'http' | 'timeout' | 'network' | 'invalid_response', readonly status?: number, readonly retryAfterSeconds?: number,
    readonly code?: 'email_taken' | 'weak_password' | 'invalid_request', readonly passwordRule?: 'length' | 'same_as_email' | 'common') {
    super('Authentication request failed')
  }
}

async function request(path: string, options: RequestInit, signal: AbortSignal, expectedStatus = 200) {
  const controller = new AbortController()
  let timedOut = false
  let rejectAbort!: (reason: unknown) => void
  const aborted = new Promise<never>((_, reject) => { rejectAbort = reject })
  const cancel = () => { controller.abort(); rejectAbort(new DOMException('Aborted', 'AbortError')) }
  signal.addEventListener('abort', cancel, { once: true })
  if (signal.aborted) cancel()
  const timer = setTimeout(() => { timedOut = true; cancel() }, 10000)
  try {
    const response = await Promise.race([fetch(path, { ...options, signal: controller.signal, credentials: 'omit' }), aborted])
    if (!response.ok) {
      const retry = response.headers.get('Retry-After')
      const seconds = retry && /^\d+$/.test(retry) ? Number(retry) : undefined
      const body = await Promise.race([response.json().catch(() => null), aborted]) as { error?: string; message?: string } | null
      const code = body?.error === 'email_taken' || body?.error === 'weak_password' || body?.error === 'invalid_request' ? body.error : undefined
      // Translate known rules; never render arbitrary error bodies or credentials.
      const rules = { 'password must be 10 to 128 characters': 'length',
        'password must not be your email address or its local part': 'same_as_email', 'password is too common': 'common' } as const
      const rule = code === 'weak_password' && body?.message && Object.hasOwn(rules, body.message)
        ? rules[body.message as keyof typeof rules] : undefined
      throw new AuthRequestError('http', response.status, seconds != null && Number.isSafeInteger(seconds) ? seconds : undefined, code, rule)
    }
    if (response.status !== expectedStatus) throw new AuthRequestError('invalid_response')
    // Keep the body under the same timeout; do not expose server error bodies.
    return await Promise.race([response.json() as Promise<unknown>, aborted])
  } catch (error) {
    if (signal.aborted) throw new DOMException('Aborted', 'AbortError')
    if (timedOut) throw new AuthRequestError('timeout')
    if (error instanceof AuthRequestError) throw error
    throw new AuthRequestError('network')
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', cancel)
  }
}

export const authApi = {
  async register(email: string, password: string, signal: AbortSignal): Promise<AccountProfile> {
    const data = await request('/api/v1/auth/register', { method: 'POST', headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: email.trim(), password }) }, signal, 201) as AccountProfile | null
    if (!data || typeof data.id !== 'string' || !data.id || typeof data.email !== 'string' || !data.email || data.role !== 'passenger') throw new AuthRequestError('invalid_response')
    return { id: data.id, email: data.email, role: data.role }
  },
  async login(email: string, password: string, signal: AbortSignal): Promise<LoginAnswer> {
    const data = await request('/api/v1/auth/login', { method: 'POST', headers: { Accept: 'application/json', 'Content-Type': 'application/json' }, body: JSON.stringify({ email, password }) }, signal) as LoginAnswer | null
    if (!data || typeof data.access_token !== 'string' || !data.access_token || data.token_type !== 'Bearer'
      || !Number.isInteger(data.expires_in) || data.expires_in <= 0 || data.expires_in > 3600) throw new AuthRequestError('invalid_response')
    return data
  },
  async me(token: string, signal: AbortSignal): Promise<AccountProfile> {
    const data = await request('/api/v1/auth/me', { headers: { Accept: 'application/json', Authorization: `Bearer ${token}` } }, signal) as AccountProfile | null
    if (!data || typeof data.id !== 'string' || !data.id || typeof data.email !== 'string'
      || !['passenger', 'operator', 'admin'].includes(data.role)) throw new AuthRequestError('invalid_response')
    return { id: data.id, email: data.email, role: data.role }
  },
}
