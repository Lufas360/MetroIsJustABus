import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { AdminApiError, type AdminRequest } from '../api'
import * as api from './api'
import CapacityForm from './CapacityForm'
import type { Device, IssuedDeviceKey } from './api'

// FR-40: one-time key issuance, revocation and disabling use the core device contract.
export default function DevicesPage({ request, issued, setIssued }: {
  request: AdminRequest
  issued: IssuedDeviceKey | null
  setIssued: (key: IssuedDeviceKey | null) => void
}) {
  const [items, setItems] = useState<Device[] | null>(null)
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState('')
  const [denied, setDenied] = useState(false)
  const [needsRefresh, setNeedsRefresh] = useState(false)
  const [id, setId] = useState('')
  const [name, setName] = useState('')
  const [kind, setKind] = useState<Device['device_type']>('bus')
  const [busId, setBusId] = useState('')
  const pending = useRef<AbortController | null>(null)

  const reportFailure = useCallback((error: unknown, mutation: boolean) => {
    if (error instanceof AdminApiError && (error.status === 403 || error.status === 401)) {
      setItems(null)
      setIssued(null)
      setDenied(true)
    }
    setError(api.deviceError(error, mutation))
  }, [setIssued])

  const read = useCallback(async (signal: AbortSignal) => {
    const devices = await api.devices(request, signal)
    if (signal.aborted) return
    setItems(devices)
    setNeedsRefresh(false)
  }, [request])

  useEffect(() => {
    const controller = new AbortController()
    pending.current = controller
    void Promise.resolve().then(() => {
      if (!controller.signal.aborted) return read(controller.signal)
    }).catch(error => {
      if (!controller.signal.aborted) reportFailure(error, false)
    }).finally(() => {
      if (!controller.signal.aborted) {
        pending.current = null
        setBusy(false)
      }
    })
    return () => {
      pending.current?.abort()
      pending.current = null
    }
  }, [read, reportFailure])

  async function run(action?: (signal: AbortSignal) => Promise<unknown>) {
    if (pending.current || denied || (action && (needsRefresh || !items))) return
    const controller = new AbortController()
    const { signal } = controller
    pending.current = controller
    setBusy(true)
    setError('')
    let writing = Boolean(action)
    try {
      await action?.(signal)
      signal.throwIfAborted()
      writing = false
      await read(signal)
    } catch (error) {
      if (signal.aborted) return
      if (action) setNeedsRefresh(true)
      reportFailure(error, writing)
    } finally {
      if (!signal.aborted) {
        pending.current = null
        setBusy(false)
      }
    }
  }

  function create(event: FormEvent) {
    event.preventDefault()
    void run(async signal => {
      await api.register(request, { id, name, device_type: kind, ...(kind === 'validator' && busId ? { bus_id: busId } : {}) }, signal)
      signal.throwIfAborted()
      setId('')
      setName('')
      setBusId('')
    })
  }

  if (denied) return <p role="alert">{error}</p>
  const mutationDisabled = busy || needsRefresh || !items
  const buses = items?.filter(device => device.device_type === 'bus' && !device.disabled) ?? []
  return <div className="admin-devices">
    <div className="admin-heading">
      <div>
        <h2>Dispositivos e chaves</h2>
        <p>Registe autocarros e validadores. As chaves completas são mostradas apenas na emissão.</p>
      </div>
      <button disabled={busy} onClick={() => void run()}>Atualizar lista</button>
    </div>
    {error && <p role="alert">{error}</p>}
    {busy && <p role="status">A processar…</p>}
    {items !== null && issued && <section className="issued-key" aria-label="Nova chave">
      <h3>Chave de {issued.device}</h3>
      <p>Guarde esta chave num local seguro antes de fechar.</p>
      <code>{issued.key}</code>
      <button onClick={() => setIssued(null)}>Já guardei — ocultar chave</button>
    </section>}
    <form className="device-form" onSubmit={create}>
      <h3>Registar dispositivo</h3>
      <label>Identificador<input required pattern="[a-z0-9][a-z0-9\-]{1,62}" maxLength={63} value={id} onChange={event => setId(event.target.value)} placeholder="bus-04" /></label>
      <label>Nome<input required maxLength={100} value={name} onChange={event => setName(event.target.value)} /></label>
      <label>Tipo
        <select value={kind} onChange={event => setKind(event.target.value as Device['device_type'])}>
          <option value="bus">Autocarro</option><option value="validator">Validador</option>
        </select>
      </label>
      {kind === 'validator' && <label>Autocarro associado
        <select value={busId} onChange={event => setBusId(event.target.value)}>
          <option value="">Sem associação</option>
          {buses.map(bus => <option key={bus.id} value={bus.id}>{bus.name} ({bus.id})</option>)}
        </select>
      </label>}
      <button disabled={mutationDisabled || (kind === 'validator' && busId !== '' && !buses.some(bus => bus.id === busId))}>Registar dispositivo</button>
    </form>
    <div className="device-list" aria-busy={busy}>
      {!busy && items?.length === 0 && <p>Sem dispositivos registados.</p>}
      {items?.map(device => <article className="device-card" key={device.id}>
        <div className="admin-heading">
          <div>
            <h3>{device.name}</h3>
            <p><code>{device.id}</code> · {device.device_type === 'bus' ? 'Autocarro' : 'Validador'} · {device.disabled ? 'Desativado' : 'Ativo'}</p>
            {device.bus_id && <p>Autocarro associado: <code>{device.bus_id}</code></p>}
          </div>
          {!device.disabled && <div className="device-actions">
            <button disabled={mutationDisabled || issued !== null} onClick={() => void run(async signal => {
              const key = await api.issue(request, device.id, signal)
              signal.throwIfAborted()
              setIssued({ ...key, device: device.id })
            })}>Emitir chave</button>
            <button disabled={mutationDisabled} onClick={() => {
              if (window.confirm(`Desativar ${device.id}? Todas as suas chaves deixarão de permitir acesso.`)) {
                void run(signal => api.disable(request, device.id, signal))
              }
            }}>Desativar dispositivo</button>
          </div>}
        </div>
        {device.capacity !== undefined && <CapacityForm key={`${device.capacity}:${device.seated}`} device={device} disabled={mutationDisabled}
          onSave={(capacity, seated) => void run(signal => api.setCapacity(request, device.id, { capacity, seated }, signal))} />}
        <ul>{device.keys.map(key => <li key={key.key_id}>
          <span><code>{key.key_hint}</code> · emitida em {api.localTime(key.created_at)} · {key.revoked_at ? `revogada em ${api.localTime(key.revoked_at)}` : device.disabled ? 'sem acesso: dispositivo desativado' : 'ativa'}</span>
          {!device.disabled && !key.revoked_at && <button disabled={mutationDisabled} onClick={() => {
            if (window.confirm(`Revogar a chave ${key.key_hint}?`)) void run(signal => api.revoke(request, key.key_id, signal))
          }}>Revogar chave</button>}
        </li>)}</ul>
      </article>)}
    </div>
  </div>
}
