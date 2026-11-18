import type { VehicleSnapshot } from '../api/types'

export function vehicleLabel(vehicle: VehicleSnapshot) {
  const status = { in_service: 'em serviço', breakdown: 'avariado', out_of_service: 'fora de serviço' }
  const delay = vehicle.delay_seconds
  const seconds = Math.abs(delay ?? 0)
  const interval = seconds < 60 ? `${seconds} s` : `${Math.floor(seconds / 60)} min${seconds % 60 ? ` ${seconds % 60} s` : ''}`
  const timing = vehicle.trip_known === false ? 'viagem não reconhecida'
    : delay == null ? 'atraso desconhecido'
      : delay === 0 ? 'a horas' : `${interval} ${delay < 0 ? 'adiantado' : 'de atraso'}`
  return `${vehicle.vehicle_id} · ${vehicle.stale ? 'posição desconhecida · ' : ''}${vehicle.status ? `${status[vehicle.status]} · ` : ''}${timing}`
}
