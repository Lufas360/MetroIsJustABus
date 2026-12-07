import { useVehicles } from '../api/useVehicles'
import { vehicleLabel } from './vehicleLabels'
import NetworkSources from '../components/NetworkSources'

export default function DevelopmentPage() {
  const { vehicles, mode, error } = useVehicles()
  return <div className="network-page development-page"><h1>Desenvolvimento</h1>
      <details className="vehicle-details"><summary>Autocarros em circulação</summary>
      <section aria-label="Autocarros">
        <h2>Autocarros</h2>
        <p role="status">{mode === 'live' ? 'Atualizações em tempo real ligadas.'
          : mode === 'connecting' ? 'A ligar as atualizações em tempo real…'
            : 'Tempo real indisponível. A consultar os autocarros periodicamente.'}</p>
        <p>Os autocarros amarelos têm posição recente; os cinzentos indicam a última posição conhecida.</p>
        {error && <p role="alert" className="error">Dados dos autocarros indisponíveis: {error}</p>}
        <ul>{vehicles.map((vehicle) => <li key={vehicle.vehicle_id}>
          {vehicleLabel(vehicle)}
        </li>)}</ul>
      </section>
      </details>
      <NetworkSources />
  </div>
}
