import type { FeatureCollection, LineString, Position } from 'geojson'
import type { RouteProperties } from './networkGeometry'

interface BandProperties {
  lineId: string
  color: string
  lane: number
}

function pointKey(point: Position) {
  return point.slice(0, 2).map(value => value.toFixed(6)).join(',')
}

function roadKey(a: Position, b: Position) {
  // Match reversed shapes and sub-metre differences in the source precision.
  const start = pointKey(a)
  const end = pointKey(b)
  if (start === end) return ''
  return start < end ? `${start}/${end}` : `${end}/${start}`
}

function splitAtStopVertices(points: Position[], vertices: Position[]) {
  if (!vertices.length) return points
  // Allow for rounding in the source coordinates, without joining separate roadways.
  const tolerance = 0.0000001
  const result = points.slice(0, 1)
  for (let index = 1; index < points.length; index++) {
    const start = points[index - 1]
    const end = points[index]
    const dx = end[0] - start[0]
    const dy = end[1] - start[1]
    const length = Math.hypot(dx, dy)
    if (length > tolerance) {
      const west = Math.min(start[0], end[0]) - tolerance
      const east = Math.max(start[0], end[0]) + tolerance
      const south = Math.min(start[1], end[1]) - tolerance
      const north = Math.max(start[1], end[1]) + tolerance
      const startKey = pointKey(start)
      const endKey = pointKey(end)
      const interior: { point: Position; fraction: number }[] = []
      for (const point of vertices) {
        const [x, y] = point
        if (x < west || x > east || y < south || y > north) continue
        const offsetX = x - start[0]
        const offsetY = y - start[1]
        if (Math.abs(offsetX * dy - offsetY * dx) > tolerance * length) continue
        const fraction = (offsetX * dx + offsetY * dy) / (length * length)
        const key = pointKey(point)
        if (fraction > 0 && fraction < 1 && key !== startKey && key !== endKey) {
          interior.push({ point, fraction })
        }
      }
      interior.sort((a, b) => a.fraction - b.fraction)
      for (const { point } of interior) result.push(point)
    }
    result.push(end)
  }
  return result
}

export function sharedRouteBands(routes: FeatureCollection<LineString, RouteProperties>, stops: Position[] = []) {
  const bands: FeatureCollection<LineString, BandProperties> = { type: 'FeatureCollection', features: [] }
  const colorsByRoad = new Map<string, Map<string, string>>()
  // Subdivide coincident segments only when a stop is already a vertex on a supplied shape.
  const stopKeys = new Set(stops.map(pointKey))
  const stopVertices = new Map<string, Position>()
  if (stopKeys.size) {
    for (const { geometry } of routes.features) {
      for (const point of geometry.coordinates) {
        const key = pointKey(point)
        if (stopKeys.has(key) && !stopVertices.has(key)) stopVertices.set(key, point)
      }
    }
  }
  const vertices = [...stopVertices.values()]
  const paths = routes.features.map(({ geometry, properties }) => {
    const points = splitAtStopVertices(geometry.coordinates, vertices)
    const keys = points.slice(1).map((end, index) => roadKey(points[index], end))
    for (const key of keys) {
      if (!key) continue
      const colors = colorsByRoad.get(key) ?? new Map<string, string>()
      colors.set(properties.lineId, properties.color)
      colorsByRoad.set(key, colors)
    }
    return { points, keys }
  })

  const drawn = new Set<string>()
  const directions = new Map<string, number>()
  for (const { points, keys } of paths) {
    let run: Position[] = []
    let members: [string, string][] = []
    let signature = ''
    const flush = () => {
      if (run.length < 2) return
      const start = pointKey(run[0])
      const end = pointKey(run[run.length - 1])
      // Reuse the orientation of continuing lines when a different variant supplies this run.
      const direction = members.reduce((sum, [id]) => sum
        + (directions.get(JSON.stringify([id, start])) ?? 0)
        - (directions.get(JSON.stringify([id, end])) ?? 0), 0)
      const sign = direction < 0 ? -1 : 1
      members.forEach(([id, color], index) => {
        bands.features.push({
          type: 'Feature', geometry: { type: 'LineString', coordinates: run },
          properties: { lineId: id, color, lane: sign * (index - (members.length - 1) / 2) || 0 },
        })
        directions.set(JSON.stringify([id, start]), -sign)
        directions.set(JSON.stringify([id, end]), sign)
      })
      run = []
    }
    keys.forEach((key, index) => {
      const lines = colorsByRoad.get(key)
      if (!lines || drawn.has(key)) {
        flush()
        members = []
        signature = ''
        return
      }

      drawn.add(key)
      const ordered = [...lines.keys()].sort()
      const next = JSON.stringify(ordered)
      if (next !== signature) {
        flush()
        members = ordered.map(id => [id, lines.get(id)!])
        signature = next
      }
      if (!run.length) run.push(points[index])
      run.push(points[index + 1])
    })
    flush()
  }
  return bands
}

type Point = readonly [number, number]

function interpolatePoint(a: Point, b: Point, t: number): Point {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

function trimRouteEnd(points: Point[], atStart: boolean, distance: number) {
  const end = atStart ? 0 : points.length - 1
  const next = atStart ? 1 : end - 1
  const length = Math.hypot(points[end][0] - points[next][0], points[end][1] - points[next][1])
  const ratio = length ? Math.min(0.45, distance / length) : 0
  const control = points[end]
  const point = interpolatePoint(control, points[next], ratio)
  points[end] = point
  return { point, control }
}

export function projectRouteBands(
  bands: ReturnType<typeof sharedRouteBands>,
  project: (point: Position) => Point,
  spacing: number,
) {
  const joins = new Map<string, { points: Point[]; atStart: boolean; color: string }[]>()
  const strokes: { color: string; points: Point[] }[] = []
  for (const { geometry, properties } of bands.features) {
    const { color, lineId, lane } = properties
    const source = geometry.coordinates
    const points = source.map(project)
    if (lane) {
      const normals = points.slice(1).map(([x, y], i) => {
        const dx = x - points[i][0]
        const dy = y - points[i][1]
        const length = Math.hypot(dx, dy) || 1
        return [-dy / length, dx / length]
      })
      const offset = lane * spacing
      points.forEach(([x, y], i) => {
        const before = normals[Math.max(0, i - 1)]
        const after = normals[Math.min(i, normals.length - 1)]
        const join = Math.max(0.5, 1 + before[0] * after[0] + before[1] * after[1])
        points[i] = [x + offset * (before[0] + after[0]) / join, y + offset * (before[1] + after[1]) / join]
      })
    }
    strokes.push({ color, points })
    for (const index of [0, points.length - 1]) {
      const key = JSON.stringify([lineId, pointKey(source[index])])
      const endpoints = joins.get(key) ?? []
      endpoints.push({ points, atStart: index === 0, color })
      joins.set(key, endpoints)
    }
  }
  for (const ends of joins.values()) {
    if (ends.length < 2) continue
    const anchors = ends.map(({ points, atStart }) => points[atStart ? 0 : points.length - 1])
    const [x, y] = anchors[0]
    if (anchors.every(([a, b]) => Math.hypot(a - x, b - y) < 0.1)) continue
    const trimmed = ends.map(({ points, atStart }) => trimRouteEnd(points, atStart, spacing * 2.5))
    if (trimmed.length === 2) {
      const [a, b] = trimmed
      const firstControl = interpolatePoint(a.point, a.control, 0.8)
      const secondControl = interpolatePoint(b.point, b.control, 0.8)
      strokes.push({
        color: ends[0].color,
        points: Array.from({ length: 13 }, (_, i) => {
          const t = i / 12
          const left = interpolatePoint(a.point, firstControl, t)
          const middle = interpolatePoint(firstControl, secondControl, t)
          const right = interpolatePoint(secondControl, b.point, t)
          return interpolatePoint(interpolatePoint(left, middle, t), interpolatePoint(middle, right, t), t)
        }),
      })
      continue
    }
    const center: Point = [
      anchors.reduce((sum, point) => sum + point[0], 0) / anchors.length,
      anchors.reduce((sum, point) => sum + point[1], 0) / anchors.length,
    ]
    for (const { point, control } of trimmed) {
      strokes.push({
        color: ends[0].color,
        points: Array.from({ length: 9 }, (_, i) => {
          const t = i / 8
          return interpolatePoint(interpolatePoint(point, control, t), interpolatePoint(control, center, t), t)
        }),
      })
    }
  }
  return strokes
}
