import { useState } from 'react'
import type { Device } from './api'

// FR-47: the new values apply to trips whose first count comes after the change.
export default function CapacityForm({ device, disabled, onSave }: {
  device: Device
  disabled: boolean
  onSave: (capacity: number, seated: number) => void
}) {
  const [capacity, setCapacity] = useState(String(device.capacity))
  const [seated, setSeated] = useState(String(device.seated))
  const unchanged = Number(capacity) === device.capacity && Number(seated) === device.seated
  return <details>
    <summary>Lotação: {device.capacity} passageiros, {device.seated} sentados</summary>
    <form className="device-form" onSubmit={event => {
      event.preventDefault()
      onSave(Number(capacity), Number(seated))
    }}>
      <label>Lotação total<input type="number" required min={1} max={2147483647} step={1} value={capacity} onChange={event => setCapacity(event.target.value)} /></label>
      <label>Lugares sentados<input type="number" required min={0} max={capacity || undefined} step={1} value={seated} onChange={event => setSeated(event.target.value)} /></label>
      <button disabled={disabled || unchanged}>Guardar lotação</button>
    </form>
  </details>
}
