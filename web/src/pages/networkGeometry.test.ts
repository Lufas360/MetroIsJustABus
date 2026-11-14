import { describe, expect, it } from 'vitest'
import type { LineDetail } from '../api/types'
import { networkGeometry } from './networkGeometry'

const line: LineDetail = { id: 'A', code: 'A', name: 'Linha A', color: '#123456', variants: [{
  id: 'out', direction: 'outbound', origin_stop_id: 'start', destination_stop_id: 'end',
  shape: [[-8.5, 40], [-8.4, 41]],
  stops: [{ position: 1, stop_id: 'start', name: 'Estação', lat: 40, lon: -8.5 }],
}] }

describe('real network geometry (FR-01.2, FR-01.3)', () => {
  it('uses API shapes, colors and longitude/latitude order; computes bounds', () => {
    const geo = networkGeometry([line])
    expect(geo.routes.features[0].geometry.coordinates).toEqual(line.variants[0].shape)
    expect(geo.routes.features[0].properties).toEqual({ lineId: 'A', code: 'A', color: '#123456', variantId: 'out' })
    expect(geo.stops.features[0].geometry.coordinates).toEqual([-8.5, 40])
    expect(geo.bounds).toEqual([-8.5, 40, -8.4, 41])
  })

  it('deduplicates shared coordinates and combines lines while preserving a separate directional platform', () => {
    const second: LineDetail = { ...line, id: 'B', code: 'B', variants: [line.variants[0], {
      ...line.variants[0], id: 'back', direction: 'inbound',
      stops: [{ ...line.variants[0].stops[0], lat: 40.001 }],
    }] }
    const geo = networkGeometry([line, second])
    expect(geo.stops.features).toHaveLength(2)
    expect(geo.stops.features[0].properties.codes).toBe('A, B')
    expect(geo.stops.features[1].geometry.coordinates).toEqual([-8.5, 40.001])
  })

  it('retains stops when shapes are missing without fabricating routes, and handles empty networks', () => {
    const geo = networkGeometry([{ ...line, variants: [{ ...line.variants[0], shape: [] }] }])
    expect(geo.routes.features).toHaveLength(0)
    expect(geo.stops.features).toHaveLength(1)
    expect(geo.bounds).toEqual([-8.5, 40, -8.5, 40])
    expect(networkGeometry([])).toEqual({ routes: { type: 'FeatureCollection', features: [] }, stops: { type: 'FeatureCollection', features: [] }, bounds: null })
  })
})
