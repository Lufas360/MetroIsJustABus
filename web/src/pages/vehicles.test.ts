import { describe, expect, it } from 'vitest'
import { vehiclesToGeoJson } from './vehicles'

describe('vehiclesToGeoJson', () => {
  it('maps vehicles to [lon, lat] points with stale flag', () => {
    const geo = vehiclesToGeoJson([
      {
        vehicle_id: 'bus-01',
        trip_id: null,
        lat: 40.2,
        lon: -8.4,
        recorded_at: '2026-10-16T10:00:00Z',
        stale: true,
      },
    ])
    expect(geo.features[0].geometry.coordinates).toEqual([-8.4, 40.2])
    expect(geo.features[0].properties).toEqual({ id: 'bus-01', stale: true })
  })
})
