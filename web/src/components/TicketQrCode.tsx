import { useCallback, useMemo, useState } from 'react'
import QRCode from 'qrcode'
import { useRequest } from '../api/useRequest'
import RequestFailure from './RequestFailure'

type QrPayload = {
  ticket_id: string
  token: string
  issued_at: string
}

function qrSvgPath(token: string): { size: number; path: string } {
  const { modules } = QRCode.create(token, { errorCorrectionLevel: 'M' })
  const size = modules.size
  let path = ''
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (modules.get(x, y)) path += `M${x},${y}h1v1h-1z`
    }
  }
  return { size, path }
}

export default function TicketQrCode({ ticketId, token }: { ticketId: string; token: string }) {
  const [copied, setCopied] = useState(false)
  const loadQr = useCallback(async (signal: AbortSignal): Promise<QrPayload> => {
    const response = await fetch('/api/v1/tickets/' + encodeURIComponent(ticketId) + '/qr', {
      headers: { Authorization: 'Bearer ' + token },
      cache: 'no-store',
      signal,
    })
    if (!response.ok) throw new Error()
    return response.json()
  }, [ticketId, token])

  const qr = useRequest(loadQr)
  const qrToken = qr.result.state === 'ready' ? qr.result.data.token : null
  const svg = useMemo(() => (qrToken ? qrSvgPath(qrToken) : null), [qrToken])

  async function copyToken(value: string) {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 2000)
    } catch {
      setCopied(false)
    }
  }

  return <div className="wallet-qr">
    {qr.result.state === 'loading' && <p role="status">A carregar código QR…</p>}
    {qr.result.state === 'error' && <RequestFailure message={qr.result.message} retry={qr.retry} />}
    {qrToken && svg && <>
      <svg
        className="wallet-qr-svg"
        role="img"
        aria-label="Código QR do bilhete"
        viewBox={`-2 -2 ${svg.size + 4} ${svg.size + 4}`}
        width="196"
        height="196"
        shapeRendering="crispEdges"
      >
        <rect x="-2" y="-2" width={svg.size + 4} height={svg.size + 4} fill="#ffffff" />
        <path d={svg.path} fill="#10252d" />
      </svg>
      <div className="wallet-qr-meta">
        <p>Apresenta este código QR ao validador a bordo.</p>
        <div className="wallet-qr-actions">
          <button type="button" onClick={() => void copyToken(qrToken)}>
            {copied ? 'Código copiado' : 'Copiar código'}
          </button>
        </div>
        <details className="wallet-qr-token">
          <summary>Código assinado</summary>
          <code>{qrToken}</code>
        </details>
      </div>
    </>}
  </div>
}
