import { useEffect, useMemo, useRef, useState } from 'react'
import { LngLat, MercatorCoordinate, Map as MapLibreMap, Popup, setWorkerUrl, type GeoJSONSource, type StyleSpecification } from 'maplibre-gl'
import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'
import busSvg from '../assets/bus.svg?raw'
import type { networkGeometry } from '../pages/networkGeometry'
import type { vehiclesToGeoJson } from '../pages/vehicles'
import type { ScheduleLink } from '../pages/scheduleLinks'
import NetworkDiagram from './NetworkDiagram'
import { streetTileTemplate } from './streetTiles'
import { projectRouteBands, sharedRouteBands } from '../pages/sharedRouteBands'

const hiddenMapDetails = new Set(['poi', 'building', 'housenumber', 'aerodrome_label'])
const streetStyle = 'https://tiles.openfreemap.org/styles/liberty'
const fallbackStyle: StyleSpecification = {
  version: 8,
  sources: { streets: { type: 'raster', tiles: [streetTileTemplate], tileSize: 256, maxzoom: 19,
    attribution: '© <a href="https://www.openstreetmap.org/copyright">OpenStreetMap contributors</a>' } },
  layers: [
    { id: 'paper', type: 'background', paint: { 'background-color': '#e9eeea' } },
    { id: 'streets', type: 'raster', source: 'streets',
      paint: { 'raster-saturation': -0.84, 'raster-contrast': -0.2, 'raster-brightness-min': 0.25 } },
  ],
}
const empty = { type: 'FeatureCollection' as const, features: [] }
const cityCenter = new LngLat(-8.4235, 40.2097)
const cityZoom = 12.35
const recenterDistance = 120
const routeZoomLevels = Array.from({ length: 25 }, (_, index) => 10 + index / 2)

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
  const [useDiagram, setUseDiagram] = useState(false)
  const [canRecenter, setCanRecenter] = useState(false)
  const zoomIn = useRef<HTMLButtonElement>(null)
  const bands = useMemo(() => sharedRouteBands(
    network.routes, network.stops.features.map(stop => stop.geometry.coordinates),
  ), [network.routes, network.stops])

  useEffect(() => {
    if (!container.current) return
    let instance: MapLibreMap
    try {
      instance = new MapLibreMap({ container: container.current, style: streetStyle, center: cityCenter, zoom: cityZoom,
        dragRotate: false, pitchWithRotate: false, attributionControl: { compact: true } })
    } catch {
      const timer = window.setTimeout(() => setUseDiagram(true), 0)
      return () => window.clearTimeout(timer)
    }
    instance.on('webglcontextlost', () => setUseDiagram(true))
    instance.on('webglcontextrestored', () => setUseDiagram(false))
    instance.on('moveend', () => {
      setCanRecenter(cityCenter.distanceTo(instance.getCenter()) >= recenterDistance)
    })
    map.current = instance
    const popup = new Popup({ closeButton: true })
    const tooltip = new Popup({ closeButton: false, closeOnClick: false, focusAfterOpen: false, className: 'map-stop-tooltip', offset: 10 })
    let disposed = false
    let loaded = false
    const fallbackTimer = window.setTimeout(() => {
      if (!loaded && !disposed) instance.setStyle(fallbackStyle, { diff: false })
    }, 8000)
    const diagramTimer = window.setTimeout(() => {
      if (!loaded && !disposed) setUseDiagram(true)
    }, 16000)
    stopPopup.current = popup
    stopTooltip.current = tooltip
    instance.on('load', () => {
      loaded = true
      window.clearTimeout(fallbackTimer)
      window.clearTimeout(diagramTimer)
      setUseDiagram(false)
      for (const layer of instance.getStyle().layers) {
        if ('source-layer' in layer && hiddenMapDetails.has(layer['source-layer'] ?? '')) {
          instance.setLayoutProperty(layer.id, 'visibility', 'none')
        }
      }
      instance.addSource('network-routes', { type: 'geojson', data: empty, maxzoom: 22, tolerance: 0.1 })
      for (const [index, zoom] of routeZoomLevels.entries()) {
        instance.addLayer({ id: `network-routes-${zoom}`, type: 'line', source: 'network-routes',
          minzoom: index === 0 ? 0 : zoom - 0.25,
          maxzoom: index === routeZoomLevels.length - 1 ? undefined : zoom + 0.25,
          filter: ['==', ['get', 'zoom'], zoom],
          layout: { 'line-join': 'round', 'line-cap': 'round' },
          paint: { 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 1.9, 15, 3.2, 19, 3.7],
            'line-color': ['get', 'color'] } })
      }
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
      window.clearTimeout(fallbackTimer)
      window.clearTimeout(diagramTimer)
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
    // Prepare all zoom levels together so the camera never waits for a source update.
    const features = routeZoomLevels.flatMap(zoom => {
      const scale = 512 * 2 ** zoom
      const spacing = zoom <= 15
        ? 2.7 + 1.6 * Math.max(0, zoom - 10) / 5
        : 4.3 + 0.7 * Math.min(4, zoom - 15) / 4
      const strokes = projectRouteBands(bands, ([lng, lat]) => {
        const { x, y } = MercatorCoordinate.fromLngLat({ lng, lat })
        return [x * scale, y * scale]
      }, spacing)
      return strokes.map(({ color, points }) => ({
          type: 'Feature' as const, properties: { color, zoom },
          geometry: { type: 'LineString' as const, coordinates: points.map(([x, y]) =>
            new MercatorCoordinate(x / scale, y / scale).toLngLat().toArray()) },
      }))
    })
    instance.getSource<GeoJSONSource>('network-routes')?.setData({ type: 'FeatureCollection', features })
    instance.getSource<GeoJSONSource>('network-stops')?.setData(network.stops)
  }, [network, bands, ready])

  useEffect(() => {
    if (ready) map.current?.getSource<GeoJSONSource>('vehicles')?.setData(vehicles)
  }, [vehicles, ready])

  const showMap = ready && !useDiagram
  return <div className="map" role="region" aria-label="Mapa da rede Metrobus">
    <div ref={container} className="map-canvas" aria-hidden={!showMap} style={{ visibility: showMap ? 'visible' : 'hidden' }} />
    {useDiagram && <NetworkDiagram network={network} bands={bands} vehicles={vehicles} onStop={onStop} />}
    {!ready && !useDiagram && network.bounds && <p className="map-empty" role="status">A preparar o mapa…</p>}
    {!network.bounds && emptyMessage && <p className="map-empty" role="status">{emptyMessage}</p>}
    {showMap && <div className="map-camera-controls" aria-label="Controlos do mapa" role="group">
      {canRecenter && <button className="map-recenter" type="button" aria-label="Recentrar em Coimbra" title="Recentrar em Coimbra" onClick={(event) => {
        setCanRecenter(false)
        map.current?.flyTo({ center: cityCenter, zoom: cityZoom })
        if (event.detail === 0) zoomIn.current?.focus()
      }}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
          <circle cx="12" cy="12" r="7" /><circle cx="12" cy="12" r="2" fill="currentColor" stroke="none" />
          <path d="M12 2v3m0 14v3M2 12h3m14 0h3" />
        </svg><span>Recentrar</span>
      </button>}
      <div className="map-zoom-controls">
        <button ref={zoomIn} type="button" aria-label="Aproximar mapa" title="Aproximar mapa" onClick={() => map.current?.zoomIn()}>+</button>
        <button type="button" aria-label="Afastar mapa" title="Afastar mapa" onClick={() => map.current?.zoomOut()}>−</button>
      </div>
    </div>}
    {useDiagram && <a className="map-attribution" href="https://www.openstreetmap.org/copyright">© OpenStreetMap contributors</a>}
  </div>
}
