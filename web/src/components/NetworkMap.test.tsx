// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import NetworkMap from './NetworkMap'
import { networkGeometry } from '../pages/networkGeometry'
import { vehiclesToGeoJson } from '../pages/vehicles'

const mock = vi.hoisted(() => ({
  listeners: new Map<string, (event?: unknown) => void>(),
  setData: vi.fn(), addSource: vi.fn(), addLayer: vi.fn(), fitBounds: vi.fn(), remove: vi.fn(), popupRemove: vi.fn(),
}))
vi.mock('maplibre-gl', () => ({
  setWorkerUrl: vi.fn(),
  Map: class {
    on(event: string, layerOrListener: unknown, listener?: unknown) {
      mock.listeners.set(event, (listener ?? layerOrListener) as () => void)
      return this
    }
    addSource = mock.addSource
    off = vi.fn()
    addLayer = mock.addLayer
    getSource = () => ({ setData: mock.setData })
    fitBounds = mock.fitBounds
    remove = mock.remove
  },
  Popup: class {
    remove = mock.popupRemove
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
  expect(mock.setData).not.toHaveBeenCalled()
  await act(async () => mock.listeners.get('load')!())
  expect(mock.addSource).toHaveBeenCalledTimes(3)
  expect(mock.setData).toHaveBeenCalledWith(geo.routes)
  expect(mock.setData).toHaveBeenCalledWith(geo.stops)
  expect(mock.setData).toHaveBeenCalledWith(vehicles)
  expect(mock.fitBounds).toHaveBeenCalledWith([-8, 40, -7, 41], { padding: 35, maxZoom: 15, duration: 0 })
  view.rerender(<NetworkMap network={networkGeometry([])} vehicles={vehicles} />)
  expect(mock.setData).toHaveBeenCalledWith({ type: 'FeatureCollection', features: [] })
  view.unmount()
  expect(mock.remove).toHaveBeenCalledOnce()
  expect(mock.popupRemove).toHaveBeenCalled()
})

it('opens plain-text schedule links for a clicked stop without interpreting its name as HTML', async () => {
  const geo = networkGeometry([{ id: 'A&1', code: 'A', name: 'A', color: '#123456', variants: [{
    id: 'out+1', direction: 'outbound', origin_stop_id: 'p', destination_stop_id: 'p', shape: [],
    stops: [{ stop_id: 'p', name: '<img src=x onerror=alert(1)>', lat: 40, lon: -8, position: 1 }],
  }] }])
  render(<NetworkMap network={geo} vehicles={vehiclesToGeoJson([])} />)
  await act(async () => mock.listeners.get('load')!())
  await act(async () => mock.listeners.get('click')!({ features: [geo.stops.features[0]] }))
  const link = screen.getByRole('link', { name: /A — <img/ })
  expect(link.getAttribute('href')).toBe('/network?line=A%261&variant=out%2B1&stop=p')
  expect(document.querySelector('img')).toBeNull()
  link.parentElement!.parentElement!.parentElement!.remove()
})
