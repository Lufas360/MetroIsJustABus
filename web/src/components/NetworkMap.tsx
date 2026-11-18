import { useEffect, useRef, useState } from 'react'
import { Map as MapLibreMap, Popup, setWorkerUrl, type GeoJSONSource, type StyleSpecification } from 'maplibre-gl'
import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'
import busSvg from '../assets/bus.svg?raw'
import type { networkGeometry } from '../pages/networkGeometry'
import type { vehiclesToGeoJson } from '../pages/vehicles'
import type { ScheduleLink } from '../pages/scheduleLinks'

const STYLE: StyleSpecification = {
  version: 8,
  sources: { osm: { type: 'raster', tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'], tileSize: 256,
    attribution: '© OpenStreetMap contributors' } },
  layers: [{ id: 'osm', type: 'raster', source: 'osm' }],
}
const empty = { type: 'FeatureCollection' as const, features: [] }

// MapLibre 6 needs an explicit bundled worker URL when consumed through Vite.
setWorkerUrl(workerUrl)

export default function NetworkMap({ network, vehicles }: {
  network: ReturnType<typeof networkGeometry>; vehicles: ReturnType<typeof vehiclesToGeoJson>
}) {
  const container = useRef<HTMLDivElement>(null)
  const map = useRef<MapLibreMap | null>(null)
  const stopPopup = useRef<Popup | null>(null)
  const [ready, setReady] = useState(false)

  useEffect(() => {
    if (!container.current) return
    const instance = new MapLibreMap({ container: container.current, style: STYLE, center: [-8.43, 40.211], zoom: 13.5 })
    map.current = instance
    const popup = new Popup({ closeButton: true })
    let disposed = false
    stopPopup.current = popup
    instance.on('load', () => {
      instance.addSource('network-routes', { type: 'geojson', data: empty })
      instance.addLayer({ id: 'network-routes', type: 'line', source: 'network-routes',
        layout: { 'line-join': 'round', 'line-cap': 'round' },
        paint: { 'line-width': 4, 'line-color': ['get', 'color'], 'line-opacity': 0.8 } })
      instance.addSource('network-stops', { type: 'geojson', data: empty })
      instance.addLayer({ id: 'network-stops', type: 'circle', source: 'network-stops',
        paint: { 'circle-radius': 5, 'circle-color': '#ffffff', 'circle-stroke-width': 2, 'circle-stroke-color': '#172b4d' } })
      instance.addSource('vehicles', { type: 'geojson', data: empty })
      for (const [id, color] of [['bus-current', '#eab308'], ['bus-stale', '#64748b']]) {
        const icon = new Image(64, 64)
        icon.onload = () => {
          if (!disposed) instance.addImage(id, icon, { pixelRatio: 2 })
        }
        icon.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(busSvg.replaceAll('#eab308', color))}`
      }
      instance.addLayer({ id: 'vehicles', type: 'symbol', source: 'vehicles',
        layout: { 'icon-image': ['case', ['get', 'stale'], 'bus-stale', 'bus-current'],
          'icon-size': 1, 'icon-allow-overlap': true, 'icon-ignore-placement': true } })
      instance.on('click', 'network-stops', (event) => {
        const feature = event.features?.[0]
        if (feature?.geometry.type !== 'Point') return
        const content = document.createElement('div')
        const title = document.createElement('p')
        title.textContent = `${feature.properties?.name} · ${feature.properties?.codes}`
        content.append(title)
        const label = document.createElement('p')
        label.textContent = 'Consultar horários:'
        content.append(label)
        const links = JSON.parse(feature.properties?.scheduleLinks ?? '[]') as ScheduleLink[]
        const list = document.createElement('ul')
        for (const link of links) {
          const item = document.createElement('li')
          const anchor = document.createElement('a')
          anchor.textContent = link.label
          anchor.href = link.href
          item.append(anchor)
          list.append(item)
        }
        content.append(list)
        popup.setLngLat(feature.geometry.coordinates as [number, number])
          .setDOMContent(content).addTo(instance)
      })
      instance.on('mouseenter', 'network-stops', () => { instance.getCanvas().style.cursor = 'pointer' })
      instance.on('mouseleave', 'network-stops', () => { instance.getCanvas().style.cursor = '' })
      setReady(true)
    })
    return () => { disposed = true; popup.remove(); stopPopup.current = null; instance.remove(); map.current = null }
  }, [])

  // Run again after style load: API responses can arrive before WebGL is ready.
  useEffect(() => {
    if (!ready) return
    const instance = map.current
    stopPopup.current?.remove()
    instance?.getSource<GeoJSONSource>('network-routes')?.setData(network.routes)
    instance?.getSource<GeoJSONSource>('network-stops')?.setData(network.stops)
    const fit = () => {
      if (network.bounds) instance?.fitBounds(network.bounds, { padding: 35, maxZoom: 15, duration: 0 })
    }
    fit()
    instance?.on('resize', fit)
    return () => { instance?.off('resize', fit) }
  }, [network, ready])

  useEffect(() => {
    if (ready) map.current?.getSource<GeoJSONSource>('vehicles')?.setData(vehicles)
  }, [vehicles, ready])

  return <div ref={container} className="map" role="region" aria-label="Mapa da rede Metrobus" aria-busy={!ready} />
}
