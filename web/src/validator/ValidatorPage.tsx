import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { newKey, validate, type Accepted, type Decision, type RejectionReason } from './api'
import { scan, type CameraFailure } from './camera'
import './validator.css'

const KEY_STORAGE = 'validator.device-key'
export const RETRY_MS = 3_000
/** How long a result stays before the next ticket can be read. */
export const RESULT_MS = 4_000
/** A code is read again only after it has been out of view this long. */
export const SAME_CODE_MS = 2_000

// The key survives a reload of the tab and is gone when the tab closes.
function storedKey(): string {
  try { return sessionStorage.getItem(KEY_STORAGE) ?? '' } catch { return '' }
}
function storeKey(key: string) {
  try {
    if (key) sessionStorage.setItem(KEY_STORAGE, key)
    else sessionStorage.removeItem(KEY_STORAGE)
  } catch { /* storage is optional: the key then lasts until a reload */ }
}

export default function ValidatorPage() {
  const [deviceKey, setDeviceKey] = useState(storedKey)
  const [rejectedKey, setRejectedKey] = useState(false)
  const forget = useCallback((rejected: boolean) => {
    storeKey('')
    setRejectedKey(rejected)
    setDeviceKey('')
  }, [])
  return <section className="validator-page">
    {deviceKey
      ? <Scanner deviceKey={deviceKey} onForget={forget} />
      : <KeyForm rejected={rejectedKey} onSave={key => { storeKey(key); setDeviceKey(key) }} />}
  </section>
}

function KeyForm({ rejected, onSave }: { rejected: boolean; onSave: (key: string) => void }) {
  const [key, setKey] = useState('')
  return <form className="validator-setup" onSubmit={event => {
    event.preventDefault()
    if (key.trim()) onSave(key.trim())
  }}>
    <h1>Configurar validador</h1>
    <p>Introduza a chave emitida por um administrador para este validador. O autocarro é o que está associado ao validador.</p>
    {rejected && <p role="alert">A chave foi recusada. Pode ter sido revogada ou não pertencer a um validador.</p>}
    <label>Chave do dispositivo
      <input type="password" required autoComplete="off" value={key} onChange={event => setKey(event.target.value)} />
    </label>
    <button>Guardar chave</button>
  </form>
}

type View =
  | { state: 'ready' }
  | { state: 'sending' }
  | { state: 'outage' }
  | { state: 'decided'; decision: Decision }
  | { state: 'problem'; message: string }

function Scanner({ deviceKey, onForget }: { deviceKey: string; onForget: (rejected: boolean) => void }) {
  const [view, setView] = useState<View>({ state: 'ready' })
  const [camera, setCamera] = useState<CameraFailure | null>(null)
  const [cameraRun, setCameraRun] = useState(0)
  const [manual, setManual] = useState('')
  const video = useRef<HTMLVideoElement>(null)
  // The ticket being decided. It keeps one idempotency key until a decision arrives (FR-25).
  const attempt = useRef<{ token: string; key: string; abort: AbortController; sending: boolean } | null>(null)
  const timer = useRef<number | undefined>(undefined)
  const lastCode = useRef({ token: '', seenAt: 0 })

  const next = useCallback(() => {
    window.clearTimeout(timer.current)
    attempt.current?.abort.abort()
    attempt.current = null
    setView({ state: 'ready' })
  }, [])

  const send = useCallback(async function send() {
    const current = attempt.current
    if (!current || current.sending) return
    window.clearTimeout(timer.current)
    current.sending = true
    const { signal } = current.abort
    const answer = await validate(deviceKey, current.token, current.key, signal)
    if (signal.aborted) return
    current.sending = false
    switch (answer.kind) {
      case 'decided':
        setView({ state: 'decided', decision: answer.decision })
        timer.current = window.setTimeout(next, RESULT_MS)
        break
      case 'unreachable':
        setView({ state: 'outage' })
        timer.current = window.setTimeout(() => void send(), RETRY_MS)
        break
      case 'bad_key':
        onForget(true)
        break
      case 'not_linked':
        setView({ state: 'problem', message: 'Este validador não está associado a um autocarro. Peça a um administrador que o registe com um autocarro.' })
        break
      case 'refused':
        setView({ state: 'problem', message: 'O pedido foi recusado. Volte a ler o bilhete.' })
        break
    }
  }, [deviceKey, next, onForget])

  const start = useCallback((token: string) => {
    if (attempt.current) return
    attempt.current = { token, key: newKey(), abort: new AbortController(), sending: false }
    setView({ state: 'sending' })
    void send()
  }, [send])

  const onCode = useCallback((token: string) => {
    const now = Date.now()
    const repeated = token === lastCode.current.token && now - lastCode.current.seenAt < SAME_CODE_MS
    // While another ticket is being decided a code is not consumed, so it is read afterwards.
    if (attempt.current && token !== attempt.current.token) return
    lastCode.current = { token, seenAt: now }
    if (!repeated) start(token)
  }, [start])

  useEffect(() => {
    const controller = new AbortController()
    void scan(video.current!, onCode, controller.signal).then(failure => {
      if (!controller.signal.aborted) setCamera(failure)
    })
    return () => controller.abort()
  }, [onCode, cameraRun])

  useEffect(() => () => {
    window.clearTimeout(timer.current)
    attempt.current?.abort.abort()
    attempt.current = null
  }, [])

  function submitManual(event: FormEvent) {
    event.preventDefault()
    const token = manual.trim()
    if (!token || attempt.current) return
    setManual('')
    start(token)
  }

  return <>
    <header className="validator-heading">
      <h1>Validador</h1>
      <button onClick={() => {
        if (window.confirm('Remover a chave deste validador?')) onForget(false)
      }}>Remover chave</button>
    </header>
    <div className="validator-camera" hidden={camera !== null}>
      <video ref={video} muted playsInline aria-label="Imagem da câmara" />
    </div>
    {camera && <div role="alert" className="validator-notice">
      <p>{cameraText[camera]}</p>
      <button onClick={() => { setCamera(null); setCameraRun(run => run + 1) }}>Tentar a câmara novamente</button>
    </div>}
    <div className="validator-result" aria-live="assertive" data-state={view.state === 'decided' ? view.decision.result : view.state}>
      <Result view={view} />
      {view.state === 'outage' && <div className="validator-actions">
        <button onClick={() => { setView({ state: 'sending' }); void send() }}>Tentar já</button>
        <button onClick={next}>Desistir deste bilhete</button>
      </div>}
      {(view.state === 'decided' || view.state === 'problem') && <button onClick={next}>Ler o próximo bilhete</button>}
    </div>
    <details className="validator-manual">
      <summary>Introduzir o código manualmente</summary>
      <form onSubmit={submitManual}>
        <label>Código do bilhete
          <input value={manual} required autoComplete="off" spellCheck={false} onChange={event => setManual(event.target.value)} />
        </label>
        <button disabled={view.state !== 'ready'}>Validar</button>
      </form>
    </details>
  </>
}

function Result({ view }: { view: View }) {
  switch (view.state) {
    case 'ready': return <p>Aponte a câmara ao código QR do bilhete.</p>
    case 'sending': return <p>A validar…</p>
    case 'outage': return <>
      <h2>Não é possível validar</h2>
      <p>Sem resposta do servidor. O bilhete não foi aceite nem recusado. A tentar novamente…</p>
    </>
    case 'problem': return <><h2>Não é possível validar</h2><p>{view.message}</p></>
    case 'decided': return view.decision.result === 'accepted'
      ? <><h2>Aceite</h2><p>{acceptedText[view.decision.kind]}</p>
        <p>Válido até {localTime(view.decision.valid_until)} · {view.decision.bus_id}</p></>
      : <><h2>Recusado</h2><p>{rejectedText[view.decision.reason] ?? view.decision.reason}</p></>
  }
}

const acceptedText: Record<Accepted['kind'], string> = {
  first: 'Primeira validação.',
  transfer: 'Nova viagem dentro da validade.',
  rescan: 'Já validado neste autocarro há instantes.',
}
const rejectedText: Record<RejectionReason, string> = {
  expired: 'O bilhete expirou.',
  used: 'O bilhete já não pode ser usado.',
  invalid: 'O código não é um bilhete válido.',
  unknown: 'O bilhete não existe.',
}
const cameraText: Record<CameraFailure, string> = {
  unsupported: 'A câmara não está disponível neste navegador. É necessária uma ligação HTTPS.',
  denied: 'O acesso à câmara foi recusado. Autorize a câmara nas definições do navegador.',
  unavailable: 'Não foi possível usar a câmara.',
}

// NFR-11. A pass can be valid for weeks, so the date is always shown.
function localTime(value: string): string {
  return new Intl.DateTimeFormat('pt-PT', {
    dateStyle: 'short', timeStyle: 'short', timeZone: 'Europe/Lisbon',
  }).format(new Date(value))
}
