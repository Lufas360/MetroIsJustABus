import { useCallback, useEffect, useState } from 'react'
import { AdminApiError, type AdminRequest } from './api'

interface Result<T> { path: string; run: number; data?: T; error?: unknown }

const denied = (error: unknown) =>
  error instanceof AdminApiError && (error.status === 401 || error.status === 403)

/**
 * Reads `path` with the staff session, again on `reload` and every `pollMs`. A failed repeat
 * keeps the last data and reports the error; a refusal drops the data (FR-43). `null` reads nothing.
 */
export function useAdminRead<T>(request: AdminRequest, path: string | null, pollMs?: number) {
  const [run, setRun] = useState(0)
  const [result, setResult] = useState<Result<T> | null>(null)

  useEffect(() => {
    if (path === null) return
    const controller = new AbortController()
    const { signal } = controller
    let timer: number | undefined
    async function read(path: string) {
      let again = pollMs !== undefined
      try {
        const data = await request<T>(path, { signal })
        if (signal.aborted) return
        setResult({ path, run, data })
      } catch (error) {
        if (signal.aborted) return
        if (denied(error)) again = false
        setResult(last => ({ path, run, error, data: denied(error) || last?.path !== path ? undefined : last.data }))
      }
      if (again) timer = window.setTimeout(() => void read(path), pollMs)
    }
    void read(path)
    return () => {
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [request, path, run, pollMs])

  const reload = useCallback(() => setRun(value => value + 1), [])
  const current = path !== null && result?.path === path ? result : null
  return {
    data: current?.data,
    error: current?.error,
    loading: path !== null && current?.run !== run,
    reload,
  }
}

export function readErrorText(error: unknown): string {
  if (error instanceof AdminApiError) {
    if (error.status === 401 || error.status === 403) return 'A sua conta não tem permissão para consultar estes dados.'
    if (error.status === 404) return 'Não foi encontrado.'
    if (error.status === 422) return 'A consulta foi recusada. Verifique os valores introduzidos.'
  }
  if (error instanceof DOMException && error.name === 'TimeoutError') return 'A consulta excedeu o tempo limite. Tente novamente.'
  return 'Não foi possível carregar os dados. Tente novamente.'
}
