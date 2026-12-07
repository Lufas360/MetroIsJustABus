import { expect, it } from 'vitest'
import type { FeatureCollection, LineString } from 'geojson'
import type { LineDetail } from '../api/types'
import { networkGeometry, type RouteProperties } from './networkGeometry'
import { projectRouteBands, sharedRouteBands } from './sharedRouteBands'

it('centres every line color on the same station coordinates and ignores reverse duplicates', () => {
  const corridor = [[-8.42, 40.21], [-8.43, 40.22], [-8.44, 40.23]]
  const reversed = [...corridor].reverse()
  const routes: FeatureCollection<LineString, RouteProperties> = {
    type: 'FeatureCollection',
    features: ['blue', 'green', 'red', 'violet', 'yellow', 'blue'].map((color, i) => ({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates: i ? reversed : [...corridor, [-8.45, 40.24]] },
      properties: { lineId: color, code: color, color, variantId: String(i) },
    })),
  }
  const bands = sharedRouteBands(routes).features
  expect(bands.slice(0, 5).map(band => band.properties)).toEqual([
    { lineId: 'blue', color: 'blue', lane: -2 }, { lineId: 'green', color: 'green', lane: -1 }, { lineId: 'red', color: 'red', lane: 0 },
    { lineId: 'violet', color: 'violet', lane: 1 }, { lineId: 'yellow', color: 'yellow', lane: 2 },
  ])
  expect(bands.slice(0, 5).map(band => band.geometry.coordinates)).toEqual(Array(5).fill(corridor))
  expect(bands).toHaveLength(6)
  expect(bands[5].properties).toEqual({ lineId: 'blue', color: 'blue', lane: 0 })
})

it('keeps the distinct part of a return route while drawing its shared stretch once', () => {
  const a = [-8.42, 40.21]
  const b = [-8.43, 40.22]
  const c = [-8.44, 40.23]
  const routes: FeatureCollection<LineString, RouteProperties> = {
    type: 'FeatureCollection',
    features: [[a, b], [c, b, a]].map((coordinates, index) => ({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates },
      properties: { lineId: 'blue', code: 'blue', color: 'blue', variantId: String(index) },
    })),
  }
  expect(sharedRouteBands(routes).features.map(route => route.geometry.coordinates)).toEqual([[a, b], [c, b]])
})

it.each([false, true])('preserves every lane when a stop is added (shape subdivided: %s)', subdivided => {
  const start: [number, number] = [-8.424, 40.21]
  const end: [number, number] = [-8.422, 40.212]
  const newStop = { stop_id: 'new', name: 'Nova paragem', lon: -8.423, lat: 40.211, position: 2 }
  const lines: LineDetail[] = ['blue', 'green', 'red'].map((color, index) => ({
    id: color, code: color, name: color, color,
    variants: [{
      id: 'out', direction: 'outbound', origin_stop_id: 'start', destination_stop_id: 'end',
      stops: index < 2 ? [newStop] : [],
      shape: index === 0 && subdivided ? [start, [newStop.lon, newStop.lat], end] : [start, end],
    }, {
      id: 'back', direction: 'inbound', origin_stop_id: 'end', destination_stop_id: 'start',
      stops: [], shape: [end, start],
    }],
  }))
  const network = networkGeometry(lines)
  expect(network.stops.features.map(stop => stop.properties.codes)).toEqual(['blue, green'])
  const bands = sharedRouteBands(network.routes, network.stops.features.map(stop => stop.geometry.coordinates))
  expect(bands.features.map(band => band.properties)).toEqual([
    { lineId: 'blue', color: 'blue', lane: -1 },
    { lineId: 'green', color: 'green', lane: 0 },
    { lineId: 'red', color: 'red', lane: 1 },
  ])
  for (const { geometry } of bands.features) {
    expect(geometry.coordinates).toEqual(subdivided ? [start, [newStop.lon, newStop.lat], end] : [start, end])
  }
  expect(projectRouteBands(bands, ([x, y]) => [x * 10000, y * 10000], 4)).toHaveLength(3)
})

it('keeps continuing colors on the same side when the next run is drawn in reverse', () => {
  const a = [-8.42, 40.21]
  const junction = [-8.43, 40.22]
  const b = [-8.44, 40.23]
  const routes: FeatureCollection<LineString, RouteProperties> = {
    type: 'FeatureCollection',
    features: ['blue', 'green', 'red'].map((color, index) => ({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates: index === 0 ? [a, junction] : [b, junction, a] },
      properties: { lineId: color, code: color, color, variantId: String(index) },
    })),
  }
  const bands = sharedRouteBands(routes).features
  expect(bands.slice(3).map(band => band.geometry.coordinates)).toEqual([[b, junction], [b, junction]])
  expect(bands.slice(3).map(band => band.properties)).toEqual([
    { lineId: 'green', color: 'green', lane: 0.5 }, { lineId: 'red', color: 'red', lane: -0.5 },
  ])
})

it('rounds a junction while keeping the two route strokes connected', () => {
  const bands = {
    type: 'FeatureCollection' as const,
    features: [
      { points: [[0, 0], [10, 0]], lane: -1 },
      { points: [[10, 0], [10, 10]], lane: 0 },
    ].map(({ points, lane }) => ({
      type: 'Feature' as const,
      properties: { lineId: 'blue', color: 'blue', lane },
      geometry: { type: 'LineString' as const, coordinates: points },
    })),
  }
  const [before, after, curve, ...other] = projectRouteBands(bands, ([x, y]) => [x, y], 4)
  expect(other).toHaveLength(0)
  expect(curve.points[0]).toEqual(before.points.at(-1))
  expect(curve.points.at(-1)).toEqual(after.points[0])
  expect(curve.points[6][0]).toBeLessThan(10)
  expect(curve.points[6][1]).toBeGreaterThan(-4)
})
