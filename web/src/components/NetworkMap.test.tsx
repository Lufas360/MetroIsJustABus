// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import NetworkMap from './NetworkMap'
import { networkGeometry } from '../pages/networkGeometry'
import { vehiclesToGeoJson } from '../pages/vehicles'

const mock = vi.hoisted(() => ({
  listeners: new Map<string, (event?: unknown) => void>(),
  setData: vi.fn(), addSource: vi.fn(), addLayer: vi.fn(), fitBounds: vi.fn(), remove: vi.fn(), popupRemove: vi.fn(),
  tooltipText: vi.fn(),
  createMap: vi.fn(),
}))
vi.mock('maplibre-gl', () => ({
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
    getSource = () => ({ setData: mock.setData })
    fitBounds = mock.fitBounds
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
}))
afterEach(() => { cleanup(); mock.listeners.clear(); vi.clearAllMocks() })

it('applies API data that arrives before map load, updates selection and removes the map on unmount', async () => {
  const geo = networkGeometry([{ id: 'A', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'q', stops: [], shape: [[-8, 40], [-7, 41]],
  }] }])
  const vehicles = vehiclesToGeoJson([{ vehicle_id: 'bus', trip_id: null, lat: 40, lon: -8, recorded_at: '', stale: true }])
  const view = render(<NetworkMap network={geo} vehicles={vehicles} />)
  expect(mock.createMap).toHaveBeenCalledWith(expect.objectContaining({
    style: expect.objectContaining({
      sources: { streets: expect.objectContaining({ type: 'raster', tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'] }) },
      layers: expect.arrayContaining([expect.objectContaining({ type: 'raster', source: 'streets' })]),
    }),
  }))
  expect(mock.setData).not.toHaveBeenCalled()
  expect(screen.getByRole('group', { name: 'Esquema da rede Metrobus' }).querySelector('polyline')).not.toBeNull()
  await act(async () => mock.listeners.get('load')!())
  expect(mock.addSource).toHaveBeenCalledTimes(3)
  expect(mock.setData).toHaveBeenCalledWith(geo.routes)
  expect(mock.setData).toHaveBeenCalledWith(geo.stops)
  expect(mock.setData).toHaveBeenCalledWith(vehicles)
  expect(mock.fitBounds).toHaveBeenCalledWith([-8, 40, -7, 41], { padding: 35, maxZoom: 15, duration: 0 })
  expect(screen.getByRole('group', { name: 'Esquema da rede Metrobus' })).toBeTruthy()
  await act(async () => mock.listeners.get('idle')!())
  expect(screen.queryByRole('group', { name: 'Esquema da rede Metrobus' })).toBeNull()
  await act(async () => mock.listeners.get('webglcontextlost')!())
  expect(screen.getByRole('group', { name: 'Esquema da rede Metrobus' })).toBeTruthy()
  view.rerender(<NetworkMap network={networkGeometry([])} vehicles={vehicles} />)
  expect(mock.setData).toHaveBeenCalledWith({ type: 'FeatureCollection', features: [] })
  view.unmount()
  expect(mock.remove).toHaveBeenCalledOnce()
  expect(mock.popupRemove).toHaveBeenCalled()
})

it('keeps stops interactive when WebGL cannot initialize', () => {
  mock.createMap.mockImplementationOnce(() => { throw new Error('WebGL unavailable') })
  const geo = networkGeometry([{ id: 'A', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'p', shape: [],
    stops: [{ stop_id: 'p', name: 'Portagem', lat: 40, lon: -8, position: 1 }],
  }] }])
  const onStop = vi.fn()
  render(<NetworkMap network={geo} vehicles={vehiclesToGeoJson([])} onStop={onStop} />)
  const diagram = screen.getByRole('group', { name: 'Esquema da rede Metrobus' })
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
