export const streetTileTemplate = 'https://tile.openstreetmap.org/{z}/{x}/{y}.png'

export function streetTileUrl(zoom: number, x: number, y: number) {
  return streetTileTemplate.replace('{z}', String(zoom)).replace('{x}', String(x)).replace('{y}', String(y))
}
