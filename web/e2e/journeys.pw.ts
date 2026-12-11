import type { Page } from '@playwright/test'
import { expect, futureJourney, json, operator, publishNotice, test } from './fixtures'

async function searchJourneys(page: Page, date: string, origin: string, destination: string) {
  await page.waitForFunction(() => document.querySelectorAll('#journey-stops option').length > 1)
  await page.getByLabel('Paragem de origem').fill(origin)
  await page.getByLabel('Paragem de destino').fill(destination)
  await page.getByLabel('Data da viagem').fill(date)
  await page.getByRole('button', { name: 'Ver viagens' }).click()
}

type ScheduledTrip = {
  planned_trip_id: string
  stop_times: { stop_id: string; name: string; expected_at: string }[]
}

async function skippedDiversionTrip(request: Parameters<typeof futureJourney>[0], date: string,
  stopId: string, startsAt: string, endsAt: string) {
  const lines = await json<{ id: string }[]>(await request.get('/api/v1/lines'))
  for (const line of lines) {
    const { trips } = await json<{ trips: ScheduledTrip[] }>(await request.get('/api/v1/trips', {
      params: { line: line.id, date },
    }))
    const trip = trips.find(item => item.stop_times.length >= 2
      && !item.stop_times.some(stop => stop.stop_id === stopId)
      && Date.parse(item.stop_times[0].expected_at) <= Date.parse(endsAt)
      && Date.parse(item.stop_times.at(-1)!.expected_at) >= Date.parse(startsAt))
    if (trip) return trip
  }
  throw new Error('No same-window scheduled trip skips the diverted stop')
}

function delayLabel(delay: number | null) {
  if (delay === null) return 'atraso desconhecido'
  if (delay === 0) return 'a horas'
  const seconds = Math.abs(delay)
  const interval = seconds < 60 ? `${seconds} s` : `${Math.floor(seconds / 60)} min${seconds % 60 ? ` ${seconds % 60} s` : ''}`
  return `${interval} ${delay < 0 ? 'adiantado' : 'de atraso'}`
}

test('reads live schedules and clears closed cancellation and diversion notices', async ({ page, request }) => {
  const { date, trip } = await futureJourney(request)
  const [origin, intermediate] = trip.stop_times
  const destination = trip.stop_times.at(-1)!
  const arrival = intermediate.arrival_at ?? intermediate.expected_at
  const diversionEnds = new Date(Date.parse(arrival) + 30 * 60_000).toISOString()
  const vehicles = await json<{ vehicle_id: string; trip_id: string | null; stale: boolean; delay_seconds: number | null }[]>(
    await request.get('/api/v1/vehicles'))
  const liveVehicle = vehicles.find(item => !item.stale && item.trip_id)
  expect(liveVehicle, 'the Compose simulator supplies a recent mapped position').toBeDefined()
  const liveTrips = await json<{ vehicle_id: string; occupancy_level: 'low' | 'medium' | 'full' | null }[]>(
    await request.get('/api/v1/live/trips'))
  const occupiedTrip = liveTrips.find(item => item.vehicle_id === liveVehicle!.vehicle_id && item.occupancy_level)
  expect(occupiedTrip, 'the Compose feed supplies a passenger occupancy label').toBeDefined()
  const token = await operator(request)
  const cancelled = 'E2E cancelamento ' + crypto.randomUUID()
  const diverted = 'E2E desvio ' + crypto.randomUUID()
  const closeCancellation = await publishNotice(request, token, {
    kind: 'cancellation', scopes: [{ kind: 'trip', id: trip.planned_trip_id }], description: cancelled,
    starts_at: origin.expected_at, ends_at: new Date(Date.parse(destination.expected_at) + 60_000).toISOString(),
  })
  let closeDiversion: (() => Promise<void>) | undefined
  try {
    closeDiversion = await publishNotice(request, token, {
      kind: 'diversion', scopes: [{ kind: 'stop', id: intermediate.stop_id }], description: diverted,
      starts_at: arrival, ends_at: diversionEnds,
    })
    await page.goto('/map')
    await expect(page.getByRole('heading', { name: 'Rede Metrobus' })).toBeVisible()
    const legend = page.getByRole('list', { name: 'Legenda das linhas' })
    const retryMap = page.getByRole('region', { name: 'Linhas no mapa' }).getByRole('button', { name: 'Tentar novamente' })
    await expect.poll(async () => {
      if (await retryMap.isVisible()) await retryMap.click()
      return legend.isVisible()
    }, { timeout: 30_000, message: 'Map catalogue loads or recovers using its retry control' }).toBe(true)
    const feed = page.locator('.map-feed')
    await expect(feed).not.toContainText('Sem posições recentes.')
    const vehicleDetails = page.locator('details.vehicle-details')
    await vehicleDetails.locator('summary').click()
    const vehicleRow = vehicleDetails.getByRole('region', { name: 'Autocarros' }).getByRole('listitem')
      .filter({ hasText: liveVehicle!.vehicle_id })
    await expect(vehicleRow).toContainText(delayLabel(liveVehicle!.delay_seconds))
    await expect(vehicleRow).not.toContainText('posição desconhecida')
    const occupancyLabels = { low: 'Ocupação baixa', medium: 'Ocupação média', full: 'Ocupação elevada' }
    const occupancyText = occupancyLabels[occupiedTrip!.occupancy_level!]
    await expect(vehicleRow).toContainText(occupancyText)
    await page.goto('/journeys')
    await searchJourneys(page, date, origin.name, destination.name)
    const journeys = page.getByRole('list', { name: 'Viagens diretas' })
    const cancelledTrip = journeys.getByRole('listitem').filter({ hasText: cancelled })
    await expect(cancelledTrip).toContainText(diverted)
    const later = new Date(Date.parse(arrival) + 60 * 60_000).toISOString()
    const skippedTrip = await skippedDiversionTrip(request, date, intermediate.stop_id, arrival, diversionEnds)
    await searchJourneys(page, date, skippedTrip.stop_times[0].name, skippedTrip.stop_times.at(-1)!.name)
    const skippedResult = page.locator('.journey-results > li').filter({
      has: page.locator(`time[datetime="${skippedTrip.stop_times[0].expected_at}"]`),
    })
    await expect(skippedResult).toBeVisible()
    await expect(skippedResult).not.toContainText(diverted)
    await searchJourneys(page, date, origin.name, destination.name)
    const outside = 'E2E desvio fora do período ' + crypto.randomUUID()
    const closeOutside = await publishNotice(request, token, {
      kind: 'diversion', scopes: [{ kind: 'stop', id: intermediate.stop_id }], description: outside,
      starts_at: later, ends_at: new Date(Date.parse(later) + 60_000).toISOString(),
    })
    try {
      await page.reload()
      await searchJourneys(page, date, origin.name, destination.name)
      await expect(cancelledTrip).toContainText(diverted)
      await expect(cancelledTrip).not.toContainText(outside)
    } finally { await closeOutside() }
    await closeCancellation()
    await closeDiversion()
    await expect(journeys.getByText(cancelled, { exact: false })).toHaveCount(0, { timeout: 40_000 })
    await expect(journeys.getByText(diverted, { exact: false })).toHaveCount(0)
    await expect(journeys.getByRole('listitem').first()).toBeVisible()
  } finally {
    try { await closeDiversion?.() } finally { await closeCancellation() }
  }
})
