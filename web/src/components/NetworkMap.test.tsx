// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import NetworkMap from './NetworkMap'
import { networkGeometry } from '../pages/networkGeometry'
import { vehiclesToGeoJson } from '../pages/vehicles'

const mock = vi.hoisted(() => ({
  listeners: new Map<string, (event?: unknown) => void>(),
  setData: vi.fn(), addSource: vi.fn(), addLayer: vi.fn(), remove: vi.fn(), popupRemove: vi.fn(),
  setLayoutProperty: vi.fn(), tooltipText: vi.fn(),
  createMap: vi.fn(), setStyle: vi.fn(), flyTo: vi.fn(), zoomOut: vi.fn(), center: [-8.4235, 40.2097] as [number, number],
}))
vi.mock('maplibre-gl', async (importOriginal) => {
  const { LngLat, MercatorCoordinate } = await importOriginal<typeof import('maplibre-gl')>()
  return {
  LngLat, MercatorCoordinate,
  setWorkerUrl: vi.fn(),
  Map: class {
    constructor(options: unknown) { mock.createMap(options) }
    on(event: string, layerOrListener: unknown, listener?: unknown) {
      mock.listeners.set(event, (listener ?? layerOrListener) as () => void)
      return this
    }
    addSource = mock.addSource
    off = vi.fn()
    addLayer = mock.addLayer
    setStyle = mock.setStyle
    getSource = () => ({ setData: mock.setData })
    getStyle = () => ({ layers: [{ id: 'buildings', 'source-layer': 'building' }, { id: 'streets', 'source-layer': 'transportation' }] })
    setLayoutProperty = mock.setLayoutProperty
    getZoom = () => 12.35
    getCenter = () => new LngLat(...mock.center)
    flyTo = mock.flyTo
    zoomOut = mock.zoomOut
    getCanvas = () => document.createElement('canvas')
    remove = mock.remove
  },
  Popup: class {
    remove = mock.popupRemove
    isOpen() { return false }
    setText(text: string) { mock.tooltipText(text); return this }
    setLngLat() { return this }
    setDOMContent(content: Node) { document.body.append(content); return this }
    addTo() { return this }
  },
}})
afterEach(() => { cleanup(); mock.listeners.clear(); vi.clearAllMocks(); vi.useRealTimers(); mock.center = [-8.4235, 40.2097] })

it('applies API data that arrives before map load, updates selection and removes the map on unmount', async () => {
  const geo = networkGeometry([{ id: 'A', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'q', stops: [], shape: [[-8, 40], [-7, 41]],
  }] }])
  const vehicles = vehiclesToGeoJson([{ vehicle_id: 'bus', trip_id: null, lat: 40, lon: -8, recorded_at: '', stale: true }])
  const view = render(<NetworkMap network={geo} vehicles={vehicles} />)
  expect(mock.createMap).toHaveBeenCalledWith(expect.objectContaining({
    center: { lng: -8.4235, lat: 40.2097 },
    zoom: 12.35,
    style: 'https://tiles.openfreemap.org/styles/liberty',
  }))
  expect(mock.setData).not.toHaveBeenCalled()
  expect(screen.queryByRole('group', { name: 'Esquema da rede Metrobus' })).toBeNull()
  expect(screen.getByRole('status').textContent).toContain('A preparar o mapa')
  await act(async () => mock.listeners.get('load')!())
  expect(mock.addSource).toHaveBeenCalledTimes(3)
  expect(mock.setLayoutProperty).toHaveBeenCalledExactlyOnceWith('buildings', 'visibility', 'none')
  expect(mock.setData).toHaveBeenCalledWith(expect.objectContaining({
    features: expect.arrayContaining([expect.objectContaining({ properties: { color: '#123456', zoom: 12.5 } })]),
  }))
  expect(mock.setData).toHaveBeenCalledWith(geo.stops)
  expect(mock.setData).toHaveBeenCalledWith(vehicles)
  expect(mock.addLayer).toHaveBeenCalledWith(expect.objectContaining({
    id: 'network-routes-12.5', minzoom: 12.25, maxzoom: 12.75,
    filter: ['==', ['get', 'zoom'], 12.5],
  }))
  expect(mock.listeners.has('zoom')).toBe(false)
  expect(mock.listeners.has('zoomend')).toBe(false)
  expect(screen.queryByRole('group', { name: 'Esquema da rede Metrobus' })).toBeNull()
  expect(screen.getByRole('button', { name: 'Aproximar mapa' })).toBeTruthy()
  await act(async () => mock.listeners.get('webglcontextlost')!())
  expect(screen.getByRole('group', { name: 'Esquema da rede Metrobus' })).toBeTruthy()
  view.rerender(<NetworkMap network={networkGeometry([])} vehicles={vehicles} />)
  expect(mock.setData).toHaveBeenCalledWith({ type: 'FeatureCollection', features: [] })
  view.unmount()
  expect(mock.remove).toHaveBeenCalledOnce()
  expect(mock.popupRemove).toHaveBeenCalled()
})

it('falls back to the existing street map if the vector map has not loaded', async () => {
  vi.useFakeTimers()
  render(<NetworkMap network={networkGeometry([])} vehicles={vehiclesToGeoJson([])} />)
  await act(async () => vi.advanceTimersByTimeAsync(8000))
  expect(mock.setStyle).toHaveBeenCalledWith(expect.objectContaining({
    sources: { streets: expect.objectContaining({ type: 'raster', tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'] }) },
  }), { diff: false })
})

it('offers recentering after the viewport moves away from Coimbra', async () => {
  const network = networkGeometry([{ id: 'A', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'q', stops: [], shape: [[-8, 40], [-7, 41]],
  }] }])
  render(<NetworkMap network={network} vehicles={vehiclesToGeoJson([])} />)
  await act(async () => mock.listeners.get('load')!())
  const control = { name: 'Recentrar em Coimbra' }
  fireEvent.click(screen.getByRole('button', { name: 'Afastar mapa' }))
  expect(mock.zoomOut).toHaveBeenCalledOnce()
  await act(async () => mock.listeners.get('moveend')!())
  expect(screen.queryByRole('button', control)).toBeNull()
  mock.center = [-8.44, 40.21]
  await act(async () => mock.listeners.get('moveend')!())
  fireEvent.click(screen.getByRole('button', control))
  expect(mock.flyTo).toHaveBeenCalledWith({ center: { lng: -8.4235, lat: 40.2097 }, zoom: 12.35 })
  expect(screen.queryByRole('button', control)).toBeNull()
})

it('keeps stops interactive when WebGL cannot initialize', async () => {
  mock.createMap.mockImplementationOnce(() => { throw new Error('WebGL unavailable') })
  const geo = networkGeometry([{ id: 'A', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'p', shape: [],
    stops: [{ stop_id: 'p', name: 'Portagem', lat: 40, lon: -8, position: 1 }],
  }] }])
  const onStop = vi.fn()
  render(<NetworkMap network={geo} vehicles={vehiclesToGeoJson([])} onStop={onStop} />)
  const diagram = await screen.findByRole('group', { name: 'Esquema da rede Metrobus' })
  expect(diagram.querySelector('image')?.getAttribute('href')).toMatch(/^https:\/\/tile\.openstreetmap\.org\/\d+\/\d+\/\d+\.png$/)
  expect(screen.getByRole('link', { name: /OpenStreetMap/ }).getAttribute('href')).toBe('https://www.openstreetmap.org/copyright')
  fireEvent.keyDown(screen.getByRole('button', { name: 'Portagem · A' }), { key: 'Enter' })
  expect(onStop).toHaveBeenCalledWith({ id: 'p', name: 'Portagem' })
})

it('opens plain-text schedule links for a clicked stop without interpreting its name as HTML', async () => {
  const geo = networkGeometry([{ id: 'A&1', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out+1', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'p', shape: [],
    stops: [{ stop_id: 'p', name: '<img src=x onerror=alert(1)>', lat: 40, lon: -8, position: 1 }],
  }] }])
  render(<NetworkMap network={geo} vehicles={vehiclesToGeoJson([])} />)
  await act(async () => mock.listeners.get('load')!())
  await act(async () => mock.listeners.get('mousemove')!({ features: [geo.stops.features[0]] }))
  expect(mock.tooltipText).toHaveBeenCalledWith('<img src=x onerror=alert(1)>')
  mock.popupRemove.mockClear()
  await act(async () => mock.listeners.get('mouseleave')!())
  expect(mock.popupRemove).toHaveBeenCalledOnce()
  await act(async () => mock.listeners.get('click')!({ features: [geo.stops.features[0]] }))
  const link = screen.getByRole('link', { name: /A — <img/ })
  expect(link.getAttribute('href')).toBe('/network?line=A%261&variant=out%2B1&stop=p')
  expect(document.querySelector('img')).toBeNull()
  link.parentElement!.parentElement!.parentElement!.remove()
})
