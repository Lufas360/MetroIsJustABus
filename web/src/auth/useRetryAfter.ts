import { useEffect, useState } from 'react'

export function useRetryAfter(until: number) {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    if (!until) return
    let active = true
    const update = () => { if (active) { const value = Date.now(); setNow(value); if (value >= until) clearInterval(timer) } }
    const timer = setInterval(update, 1000)
    void Promise.resolve().then(update)
    return () => { active = false; clearInterval(timer) }
  }, [until])
  return Math.max(0, Math.ceil((until - now) / 1000))
}
