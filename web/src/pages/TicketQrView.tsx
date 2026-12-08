import { useEffect, useState } from 'react'
import { QRCodeSVG } from 'qrcode.react'
import { loadTicketQr, TicketQrError } from '../api/ticketQr'
import RequestFailure from '../components/RequestFailure'

type Result =
  | { kind: 'loading' | 'session' | 'unavailable' | 'retry' }
  | { kind: 'ready'; credential: string }

interface Props {
  ticketId: string
  session: string
  label: string
  onClose(): void
  onExpired?: () => void
}

export default function TicketQrView({ ticketId, session, label, onClose, onExpired }: Props) {
  const [result, setResult] = useState<Result>({ kind: 'loading' })
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    const controller = new AbortController()
    const timer = window.setTimeout(() => {
      controller.abort()
      setResult({ kind: 'retry' })
    }, 10000)
    void loadTicketQr(ticketId, session, controller.signal).then(
      credential => {
        if (!controller.signal.aborted) setResult({ kind: 'ready', credential })
      },
      error => {
        if (!controller.signal.aborted) {
          setResult({ kind: error instanceof TicketQrError ? error.kind : 'retry' })
        }
      },
    ).finally(() => window.clearTimeout(timer))
    return () => {
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [ticketId, session, attempt])

  useEffect(() => {
    if (result.kind === 'session') onExpired?.()
  }, [result.kind, onExpired])

  if (result.kind === 'session') return <p role="alert">A sessão expirou. Inicia sessão para aceder ao bilhete.</p>

  function retry() {
    setResult({ kind: 'loading' })
    setAttempt(value => value + 1)
  }

  return <section aria-label={label} className="ticket-qr-view">
    <h3>{label}</h3>
    {result.kind === 'loading' && <p role="status">A carregar o código QR…</p>}
    {result.kind === 'ready' && <QRCodeSVG value={result.credential} title="QR do bilhete"
      size={240} marginSize={4} role="img" aria-label="QR do bilhete" />}
    {result.kind === 'retry' && <RequestFailure message="Não foi possível carregar o código QR." retry={retry} />}
    {result.kind === 'unavailable' && <p role="alert">Este bilhete não está disponível para apresentação.</p>}
    <button type="button" onClick={onClose}>Fechar código QR</button>
  </section>
}
