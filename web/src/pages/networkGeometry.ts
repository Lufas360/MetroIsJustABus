import type { FeatureCollection, LineString, Point } from 'geojson'
import type { LineDetail } from '../api/types'
import { scheduleHref, type ScheduleLink } from './scheduleLinks'

export interface RouteProperties { lineId: string; code: string; color: string; variantId: string }
export interface StopProperties { stopId: string; name: string; codes: string; scheduleLinks: string }

// The network contract already uses GeoJSON coordinate order: [longitude, latitude].
export function networkGeometry(lines: LineDetail[]) {
  const routes: FeatureCollection<LineString, RouteProperties> = { type: 'FeatureCollection', features: [] }
  const stops: FeatureCollection<Point, StopProperties> = { type: 'FeatureCollection', features: [] }
  const uniqueStops = new Map<string, { stopId: string; name: string; coordinates: [number, number]; codes: Set<string>; links: Map<string, ScheduleLink> }>()
  for (const line of lines) {
    for (const variant of line.variants) {
      // Missing shapes are not replaced by straight lines between stops.
      if (variant.shape.length >= 2) routes.features.push({
        type: 'Feature', geometry: { type: 'LineString', coordinates: variant.shape },
        properties: { lineId: line.id, code: line.code, color: line.color, variantId: variant.id },
      })
      for (const stop of variant.stops) {
        const endpointName = (id: string) => variant.stops.find((item) => item.stop_id === id)?.name ?? id
        const link = { label: `${line.code} — ${endpointName(variant.origin_stop_id)} → ${endpointName(variant.destination_stop_id)}`,
          href: scheduleHref({ lineId: line.id, variantId: variant.id, stopId: stop.stop_id }) }
        // Preserve separate platforms when one stop id has different directional coordinates.
        const key = JSON.stringify([stop.stop_id, stop.lon, stop.lat])
        const existing = uniqueStops.get(key)
        if (existing) { existing.codes.add(line.code); existing.links.set(link.href, link) }
        else uniqueStops.set(key, { stopId: stop.stop_id, name: stop.name, coordinates: [stop.lon, stop.lat], codes: new Set([line.code]), links: new Map([[link.href, link]]) })
      }
    }
  }
  for (const stop of uniqueStops.values()) stops.features.push({
    type: 'Feature', geometry: { type: 'Point', coordinates: stop.coordinates },
    properties: { stopId: stop.stopId, name: stop.name, codes: [...stop.codes].join(', '), scheduleLinks: JSON.stringify([...stop.links.values()]) },
  })
  const coordinates = [
    ...routes.features.flatMap((route) => route.geometry.coordinates),
    ...stops.features.map((stop) => stop.geometry.coordinates),
  ]
  const bounds = coordinates.length ? coordinates.reduce<[number, number, number, number]>(
    ([west, south, east, north], [lon, lat]) => [Math.min(west, lon), Math.min(south, lat), Math.max(east, lon), Math.max(north, lat)],
    [Infinity, Infinity, -Infinity, -Infinity],
  ) : null
  return { routes, stops, bounds }
}
