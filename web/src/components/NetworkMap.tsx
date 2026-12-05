import { useEffect, useRef, useState } from 'react'
import { Map as MapLibreMap, Popup, setWorkerUrl, type GeoJSONSource, type StyleSpecification } from 'maplibre-gl'
import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'
import busSvg from '../assets/bus.svg?raw'
import type { networkGeometry } from '../pages/networkGeometry'
import type { vehiclesToGeoJson } from '../pages/vehicles'
import type { ScheduleLink } from '../pages/scheduleLinks'
import NetworkDiagram from './NetworkDiagram'
import { streetTileTemplate } from './streetTiles'

const STYLE: StyleSpecification = {
  version: 8,
  sources: { streets: { type: 'raster', tiles: [streetTileTemplate], tileSize: 256, maxzoom: 19 } },
  layers: [
    { id: 'paper', type: 'background', paint: { 'background-color': '#e4f0ef' } },
    { id: 'streets', type: 'raster', source: 'streets', paint: { 'raster-saturation': -0.25 } },
  ],
}
const empty = { type: 'FeatureCollection' as const, features: [] }

// MapLibre 6 needs an explicit bundled worker URL when consumed through Vite.
setWorkerUrl(workerUrl)

export default function NetworkMap({ network, vehicles, onStop, emptyMessage }: {
  network: ReturnType<typeof networkGeometry>; vehicles: ReturnType<typeof vehiclesToGeoJson>; onStop?: (stop: { id: string; name: string }) => void
  emptyMessage?: string
}) {
  const container = useRef<HTMLDivElement>(null)
  const map = useRef<MapLibreMap | null>(null)
  const stopPopup = useRef<Popup | null>(null)
  const stopTooltip = useRef<Popup | null>(null)
  const [ready, setReady] = useState(false)
  const [drawn, setDrawn] = useState<typeof network | null>(null)

  useEffect(() => {
    if (!container.current) return
    let instance: MapLibreMap
    try {
      instance = new MapLibreMap({ container: container.current, style: STYLE, center: [-8.43, 40.211], zoom: 13.5, attributionControl: false })
    } catch {
      // The SVG stays available when this browser cannot initialize WebGL.
      return
    }
    instance.on('webglcontextlost', () => setDrawn(null))
    map.current = instance
    const popup = new Popup({ closeButton: true })
    const tooltip = new Popup({ closeButton: false, closeOnClick: false, focusAfterOpen: false, className: 'map-stop-tooltip', offset: 10 })
    let disposed = false
    stopPopup.current = popup
    stopTooltip.current = tooltip
    instance.on('load', () => {
      instance.addSource('network-routes', { type: 'geojson', data: empty })
      instance.addLayer({ id: 'network-routes', type: 'line', source: 'network-routes',
        layout: { 'line-join': 'round', 'line-cap': 'round' },
        paint: { 'line-width': 5, 'line-color': ['get', 'color'] } })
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
          'icon-size': ['interpolate', ['linear'], ['zoom'], 10, 0.65, 16, 1],
          'icon-allow-overlap': true, 'icon-ignore-placement': true } })
      instance.on('click', 'network-stops', (event) => {
        const feature = event.features?.[0]
        if (feature?.geometry.type !== 'Point') return
        tooltip.remove()
        if (feature.properties?.stopId) onStop?.({ id: feature.properties.stopId, name: feature.properties.name })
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
      instance.on('mousemove', 'network-stops', (event) => {
        const feature = event.features?.[0]
        if (feature?.geometry.type !== 'Point' || !feature.properties?.name) return
        instance.getCanvas().style.cursor = 'pointer'
        if (popup.isOpen()) return
        tooltip.setLngLat(feature.geometry.coordinates as [number, number]).setText(feature.properties.name)
        if (!tooltip.isOpen()) tooltip.addTo(instance)
      })
      instance.on('mouseleave', 'network-stops', () => {
        instance.getCanvas().style.cursor = ''
        tooltip.remove()
      })
      setReady(true)
    })
    return () => {
      disposed = true
      tooltip.remove()
      popup.remove()
      stopTooltip.current = null
      stopPopup.current = null
      instance.remove()
      map.current = null
    }
  }, [onStop])

  // Run again after style load: API responses can arrive before WebGL is ready.
  useEffect(() => {
    if (!ready) return
    const instance = map.current
    if (!instance) return
    stopPopup.current?.remove()
    stopTooltip.current?.remove()
    const showMap = () => { setDrawn(network); instance.off('idle', showMap) }
    const restoreMap = () => { instance.on('idle', showMap) }
    instance.on('idle', showMap)
    instance.on('webglcontextrestored', restoreMap)
    instance.getSource<GeoJSONSource>('network-routes')?.setData(network.routes)
    instance.getSource<GeoJSONSource>('network-stops')?.setData(network.stops)
    const fit = () => {
      if (network.bounds) instance?.fitBounds(network.bounds, { padding: 35, maxZoom: 15, duration: 0 })
    }
    fit()
    instance?.on('resize', fit)
    return () => {
      instance.off('resize', fit)
      instance.off('idle', showMap)
      instance.off('webglcontextrestored', restoreMap)
    }
  }, [network, ready])

  useEffect(() => {
    if (ready) map.current?.getSource<GeoJSONSource>('vehicles')?.setData(vehicles)
  }, [vehicles, ready])

  const showDiagram = drawn !== network || !network.bounds
  return <div className="map" role="region" aria-label="Mapa da rede Metrobus">
    <div ref={container} className="map-canvas" aria-hidden={showDiagram} style={{ visibility: showDiagram ? 'hidden' : 'visible' }} />
    {showDiagram && <NetworkDiagram network={network} vehicles={vehicles} onStop={onStop} />}
    {!network.bounds && emptyMessage && <p className="map-empty" role="status">{emptyMessage}</p>}
    <a className="map-attribution" href="https://www.openstreetmap.org/copyright">© OpenStreetMap contributors</a>
  </div>
}
