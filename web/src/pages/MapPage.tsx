import { useEffect, useRef, useState } from 'react'
import { Map as MapLibreMap, type GeoJSONSource, type StyleSpecification } from 'maplibre-gl'
import { api } from '../api/client'
import type { VehicleSnapshot } from '../api/types'
import { vehiclesToGeoJson } from './vehicles'

const COIMBRA: [number, number] = [-8.43, 40.211]
const POLL_MS = 3000

// OpenStreetMap raster tiles: fine for development. Production needs a tile provider
// whose usage policy allows the expected traffic.
const STYLE: StyleSpecification = {
  version: 8,
  sources: {
    osm: {
      type: 'raster',
      tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'],
      tileSize: 256,
      attribution: '© OpenStreetMap contributors',
    },
  },
  layers: [{ id: 'osm', type: 'raster', source: 'osm' }],
}

// Live buses (FR-15). Polling is the scaffold; replace with SSE/WebSocket.
// Real line shapes and stations come next (FR-01.2, FR-01.3).
export default function MapPage() {
  const container = useRef<HTMLDivElement>(null)
  const map = useRef<MapLibreMap | null>(null)
  const [vehicles, setVehicles] = useState<VehicleSnapshot[]>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!container.current) return
    const instance = new MapLibreMap({
      container: container.current,
      style: STYLE,
      center: COIMBRA,
      zoom: 13.5,
    })
    instance.on('load', () => {
      instance.addSource('vehicles', { type: 'geojson', data: vehiclesToGeoJson([]) })
      instance.addLayer({
        id: 'vehicles',
        type: 'circle',
        source: 'vehicles',
        paint: {
          'circle-radius': 8,
          'circle-color': ['case', ['get', 'stale'], '#9ca3af', '#2563eb'],
          'circle-stroke-width': 2,
          'circle-stroke-color': '#ffffff',
        },
      })
    })
    map.current = instance
    return () => instance.remove()
  }, [])

  useEffect(() => {
    let cancelled = false
    const load = () =>
      api
        .vehicles()
        .then((list) => {
          if (cancelled) return
          setVehicles(list)
          setError(null)
        })
        .catch((e: Error) => !cancelled && setError(e.message))
    load()
    const timer = setInterval(load, POLL_MS)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [])

  useEffect(() => {
    const source = map.current?.getSource<GeoJSONSource>('vehicles')
    source?.setData(vehiclesToGeoJson(vehicles))
  }, [vehicles])

  return (
    <div className="map-page">
      <div ref={container} className="map" />
      <aside className="map-panel">
        <h2>Autocarros</h2>
        {error && <p className="error">Dados em tempo real indisponíveis: {error}</p>}
        <ul>
          {vehicles.map((v) => (
            <li key={v.vehicle_id}>
              {v.vehicle_id} {v.stale ? '· posição desconhecida' : ''}
            </li>
          ))}
        </ul>
      </aside>
    </div>
  )
}
