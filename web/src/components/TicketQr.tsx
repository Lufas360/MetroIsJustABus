import { useCallback } from 'react'
import { QRCodeSVG } from 'qrcode.react'
import { useRequest } from '../api/useRequest'
import RequestFailure from './RequestFailure'

// FR-23: the API signs the token. Render it in memory only, while this ticket is open.
export default function TicketQr({ ticketId, token, onSessionExpired }: {
  ticketId: string
  token: string
  onSessionExpired: () => void
}) {
  const load = useCallback(async (signal: AbortSignal) => {
    const response = await fetch('/api/v1/tickets/' + encodeURIComponent(ticketId) + '/qr', {
      headers: { Authorization: 'Bearer ' + token },
      cache: 'no-store',
      signal,
    })
    if (response.status === 401) return { state: 'expired' } as const
    if (response.status === 403 || response.status === 404) return { state: 'unavailable' } as const
    if (!response.ok) throw new Error()

    const data = await response.json() as { ticket_id?: unknown; token?: unknown } | null
    if (data?.ticket_id !== ticketId || typeof data.token !== 'string' || !data.token || data.token.length > 256) {
      throw new Error()
    }
    return { state: 'qr', value: data.token } as const
  }, [ticketId, token])
  const { result, retry } = useRequest(load)

  if (result.state === 'loading') return <p role="status">A preparar o código QR…</p>
  if (result.state === 'error') return <RequestFailure message={result.message} retry={retry} />
  if (result.data.state === 'expired') return <div className="request-failure">
    <p role="alert">A sessão terminou. Entra novamente para ver o código QR.</p>
    <button type="button" onClick={onSessionExpired}>Iniciar sessão novamente</button>
  </div>
  if (result.data.state === 'unavailable') return <p role="alert">O código QR deste bilhete está indisponível.</p>
  return <figure className="ticket-qr-code">
    <QRCodeSVG value={result.data.value} title="Código QR do bilhete" size={256} level="M" marginSize={4} />
    <figcaption>Apresenta este código ao validador.</figcaption>
  </figure>
}
