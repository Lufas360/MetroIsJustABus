import { describe, expect, it } from 'vitest'
import type { VehicleSnapshot } from '../api/types'
import { vehicleLabel } from './vehicleLabels'

const base: VehicleSnapshot = { vehicle_id: 'bus', trip_id: null, lat: 40, lon: -8, recorded_at: '', stale: false }
describe('passenger vehicle labels', () => {
  it.each([[null, 'atraso desconhecido'], [undefined, 'atraso desconhecido'], [0, 'a horas'],
    [-90, '1 min 30 s adiantado'], [15, '15 s de atraso'], [300, '5 min de atraso']])('labels signed delay %s', (delay_seconds, expected) => {
    expect(vehicleLabel({ ...base, delay_seconds })).toContain(expected)
  })
  it('shows unknown trip and stale status without claiming a known delay', () => {
    const label = vehicleLabel({ ...base, stale: true, status: 'breakdown', trip_known: false, delay_seconds: 60 })
    expect(label).toContain('posição desconhecida')
    expect(label).toContain('avariado')
    expect(label).toContain('viagem não reconhecida')
    expect(label).not.toContain('de atraso')
  })
})
