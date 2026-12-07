import { useMemo } from 'react'
import type { Position } from 'geojson'
import type { networkGeometry } from '../pages/networkGeometry'
import { projectRouteBands, type sharedRouteBands } from '../pages/sharedRouteBands'
import type { vehiclesToGeoJson } from '../pages/vehicles'
import { streetTileUrl } from './streetTiles'

type Props = {
  network: ReturnType<typeof networkGeometry>
  bands: ReturnType<typeof sharedRouteBands>
  vehicles: ReturnType<typeof vehiclesToGeoJson>
  onStop?: (stop: { id: string; name: string }) => void
}

const width = 720
const height = 480
const inset = 24
const tileSize = 256

// Coordinates in the same normalized Web Mercator space as the street tiles.
function mercator([lon, lat]: Position) {
  const radians = Math.max(-85.05112878, Math.min(85.05112878, lat)) * Math.PI / 180
  return [(lon + 180) / 360, (1 - Math.asinh(Math.tan(radians)) / Math.PI) / 2] as const
}

function visibleTiles(centerX: number, centerY: number, scale: number) {
  const zoom = Math.min(19, Math.max(0, Math.round(Math.log2(scale / tileSize))))
  const tilesPerSide = 2 ** zoom
  const size = scale / tilesPerSide
  const left = centerX * tilesPerSide - width / (2 * size)
  const top = centerY * tilesPerSide - height / (2 * size)
  const tiles = []
  for (let x = Math.max(0, Math.floor(left)); x < Math.min(tilesPerSide, Math.ceil(left + width / size)); x++) {
    for (let y = Math.max(0, Math.floor(top)); y < Math.min(tilesPerSide, Math.ceil(top + height / size)); y++) {
      tiles.push({ href: streetTileUrl(zoom, x, y), x: (x - left) * size, y: (y - top) * size, size })
    }
  }
  return tiles
}

export default function NetworkDiagram({ network, bands, vehicles, onStop }: Props) {
  const drawing = useMemo(() => {
    if (!network.bounds) return null
    const [west, south, east, north] = network.bounds
    const [left, top] = mercator([west, north])
    const [right, bottom] = mercator([east, south])
    const centerX = (left + right) / 2
    const centerY = (top + bottom) / 2
    const scale = Math.min(
      (width - 2 * inset) / Math.max(right - left, 1 / 360000),
      (height - 2 * inset) / Math.max(bottom - top, 1 / 360000),
    )
    const project = (point: Position) => {
      const [x, y] = mercator(point)
      return [width / 2 + (x - centerX) * scale, height / 2 + (y - centerY) * scale] as const
    }
    return {
      project,
      tiles: visibleTiles(centerX, centerY, scale),
      bands: projectRouteBands(bands, project, 3.2).map(({ color, points }, index) => ({
        index, color, points: points.map(point => point.join(',')).join(' '),
      })),
    }
  }, [network, bands])

  if (!drawing) return null
  return <svg className="network-diagram" viewBox={`0 0 ${width} ${height}`} role="group" aria-label="Esquema da rede Metrobus">
    <g className="map-street-tiles" aria-hidden="true">
      {drawing.tiles.map(tile => <image key={tile.href} href={tile.href} x={tile.x} y={tile.y} width={tile.size} height={tile.size} />)}
    </g>
    {drawing.bands.map(band => <polyline key={band.index} points={band.points} fill="none" stroke={band.color}
      strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />)}
    {network.stops.features.map(({ geometry, properties }) => {
      const [x, y] = drawing.project(geometry.coordinates)
      const label = `${properties.name} · ${properties.codes}`
      const select = () => onStop?.({ id: properties.stopId, name: properties.name })
      return <circle key={JSON.stringify([properties.stopId, geometry.coordinates])} cx={x} cy={y} r={5} fill="white"
        stroke="#172b4d" strokeWidth="2" role={onStop ? 'button' : undefined} aria-label={label} tabIndex={onStop ? 0 : undefined}
        onClick={select} onKeyDown={(event) => {
          if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); select() }
        }}><title>{label}</title></circle>
    })}
    {vehicles.features.map(({ properties, geometry }) => {
      const [x, y] = drawing.project(geometry.coordinates)
      return <rect key={properties.id} x={x - 5} y={y - 5} width="10" height="10" rx="2" fill={properties.stale ? '#64748b' : '#eab308'}
        stroke="#172b4d" pointerEvents="none" />
    })}
  </svg>
}
