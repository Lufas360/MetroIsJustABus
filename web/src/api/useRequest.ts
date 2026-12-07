import { useCallback, useEffect, useState } from 'react'
import { ApiRequestError } from './client'

// Each request is bounded, and cleanup ignores even a transport that fails to abort.
export function useRequest<T>(load: (signal: AbortSignal) => Promise<T>, notFound = 'A linha selecionada não foi encontrada.', retryTransient = false) {
  const [result, setResult] = useState<
    { state: 'loading' } | { state: 'ready'; data: T } | { state: 'error'; message: string }
  >({ state: 'loading' })
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let active = true
    let cancel = () => {}
    async function request() {
      const retries = retryTransient ? 1 : 0
      for (let attempt = 0; attempt <= retries; attempt++) {
        const controller = new AbortController()
        const timer = window.setTimeout(() => controller.abort(), 10000)
        cancel = () => { window.clearTimeout(timer); controller.abort() }
        try {
          const data = await load(controller.signal)
          if (active) setResult({ state: 'ready', data })
          return
        } catch (error: unknown) {
          if (!active) return
          const timedOut = controller.signal.aborted
          const transient = timedOut || error instanceof TypeError
            || (error instanceof ApiRequestError && error.status >= 500)
          if (transient && attempt < retries) continue
          const message = timedOut
            ? 'O pedido demorou demasiado. Tenta novamente.'
            : error instanceof ApiRequestError && error.status === 404
              ? notFound
              : 'Não foi possível carregar os dados. Tenta novamente.'
          setResult({ state: 'error', message })
        } finally {
          window.clearTimeout(timer)
        }
      }
    }
    void request()
    return () => { active = false; cancel() }
  }, [load, attempt, notFound, retryTransient])
  const retry = useCallback(() => {
    setResult({ state: 'loading' })
    setAttempt((value) => value + 1)
  }, [])
  return { result, retry }
}

