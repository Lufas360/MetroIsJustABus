import { useCallback, useEffect, useState } from 'react'
import { ApiRequestError } from './client'

// Each request is bounded, and cleanup ignores even a transport that fails to abort.
export function useRequest<T>(load: (signal: AbortSignal) => Promise<T>, notFound = 'A linha selecionada não foi encontrada.') {
  const [result, setResult] = useState<
    { state: 'loading' } | { state: 'ready'; data: T } | { state: 'error'; message: string }
  >({ state: 'loading' })
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    const controller = new AbortController()
    let active = true
    const timer = window.setTimeout(() => controller.abort(), 10000)
    load(controller.signal).then(
      (data) => { if (active) setResult({ state: 'ready', data }) },
      (error: unknown) => {
        if (!active) return
        const message = controller.signal.aborted
          ? 'O pedido demorou demasiado. Tenta novamente.'
          : error instanceof ApiRequestError && error.status === 404
            ? notFound
            : 'Não foi possível carregar os dados. Tenta novamente.'
        setResult({ state: 'error', message })
      },
    ).finally(() => window.clearTimeout(timer))
    return () => { active = false; window.clearTimeout(timer); controller.abort() }
  }, [load, attempt, notFound])
  const retry = useCallback(() => {
    setResult({ state: 'loading' })
    setAttempt((value) => value + 1)
  }, [])
  return { result, retry }
}

