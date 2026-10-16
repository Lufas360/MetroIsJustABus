import type { FeatureCollection, Point } from 'geojson'
import type { VehicleSnapshot } from '../api/types'

export function vehiclesToGeoJson(
  vehicles: VehicleSnapshot[],
): FeatureCollection<Point, { id: string; stale: boolean }> {
  return {
    type: 'FeatureCollection',
    features: vehicles.map((v) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [v.lon, v.lat] },
      properties: { id: v.vehicle_id, stale: v.stale },
    })),
  }
}
