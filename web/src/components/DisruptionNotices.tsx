
import type { Disruption } from '../api/disruptions'

export default function DisruptionNotices({ alerts }: { alerts: Disruption[] }) {
  return alerts.map(alert => <p key={alert.id} className="trip-disruption">
    <strong>{alert.kind === 'cancellation' ? 'Viagem cancelada' : 'Desvio'}</strong>
    {' · '}{alert.description}
  </p>)
}
