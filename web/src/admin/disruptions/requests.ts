import { useCallback, useEffect, useRef, useState } from 'react'
import { failure, permissionDenied, type DisruptionFailure } from './api'

type Loader<T> = (signal: AbortSignal) => Promise<T>

type Result<T> = { data: T } | { error: DisruptionFailure }

export function useRead<T>(load: Loader<T>, deny: (error: DisruptionFailure) => void) {
  const [revision, setRevision] = useState(0)
  const [settled, setSettled] = useState<{ load: Loader<T>; revision: number; result: Result<T> }>()
  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    async function read() {
      try {
        const data = await load(signal)
        if (!signal.aborted) setSettled({ load, revision, result: { data } })
      } catch (cause) {
        if (signal.aborted) return
        const error = failure(cause)
        if (permissionDenied(error)) deny(error)
        else setSettled({ load, revision, result: { error } })
      }
    }
    void read()
    return () => controller.abort()
  }, [load, revision, deny])

  const reload = useCallback(() => setRevision((value) => value + 1), [])
  const result = settled?.load === load && settled.revision === revision ? settled.result : undefined
  return { result, reload }
}

export function useWrite(deny: (error: DisruptionFailure) => void) {
  const active = useRef<AbortController | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => () => active.current?.abort(), [])
  return {
    busy,
    async run<T>(write: Loader<T>, success: (value: T) => void, failed: (error: DisruptionFailure) => void) {
      if (active.current) return
      const controller = new AbortController()
      active.current = controller
      setBusy(true)
      try {
        const data = await write(controller.signal)
        if (!controller.signal.aborted) success(data)
      } catch (cause) {
        if (controller.signal.aborted) return
        const error = failure(cause)
        if (permissionDenied(error)) deny(error)
        else failed(error)
      } finally {
        active.current = null
        if (!controller.signal.aborted) setBusy(false)
      }
    },
  }
}
