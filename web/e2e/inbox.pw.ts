import { execFileSync } from 'node:child_process'
import { env } from 'node:process'
import { fileURLToPath } from 'node:url'
import { expect, futureJourney, operator, passenger, publishNotice, signIn, test } from './fixtures'

const project = env.PASSENGER_E2E_DISPOSABLE_PROJECT
if (project && !/^metro-019-[a-z0-9-]+$/.test(project)) throw new Error('Use a dedicated metro-019 Compose project for the outage test')

function notifications(action: 'stop' | 'start') {
  if (!project) return
  execFileSync('docker', ['compose', '-p', project, action, 'notifications'], {
    cwd: fileURLToPath(new URL('../..', import.meta.url)), stdio: 'pipe', timeout: 20_000,
  })
}

test('receives and persists an in-app notification for a line subscription', async ({ page, request }) => {
  const account = await passenger(request)
  const { date, trip } = await futureJourney(request)
  await page.goto('/notifications/subscriptions')
  await page.getByRole('link', { name: 'Iniciar sessão' }).click()
  await signIn(page, account)
  await page.locator('#subscription-target').selectOption(trip.line_id)
  await page.getByRole('button', { name: 'Subscrever', exact: true }).click()
  const subscribed = ['Linha ' + trip.line_id]
  await expect(page.getByRole('button', { name: 'Cancelar subscrição de ' + subscribed[0], exact: true })).toBeVisible()
  try {
    await page.getByLabel('Tipo', { exact: true }).selectOption('stop')
    const stopId = trip.stop_times[0].stop_id
    await page.locator('#subscription-target').selectOption(stopId)
    await page.getByRole('button', { name: 'Subscrever', exact: true }).click()
    subscribed.push('Paragem ' + stopId)
    await expect(page.getByRole('button', { name: 'Cancelar subscrição de ' + subscribed.at(-1), exact: true })).toBeVisible()
    await page.getByLabel('Tipo', { exact: true }).selectOption('trip')
    await page.getByLabel('Linha da viagem').selectOption(trip.line_id)
    await page.getByLabel('Data de serviço').fill(date)
    await page.locator('#subscription-target').selectOption(trip.dated_trip_id)
    await page.getByRole('button', { name: 'Subscrever', exact: true }).click()
    subscribed.push('Viagem ' + trip.dated_trip_id)
    await expect(page.getByRole('button', { name: 'Cancelar subscrição de ' + subscribed.at(-1), exact: true })).toBeVisible()
    await page.getByRole('link', { name: 'Voltar às notificações' }).click()
    const description = 'E2E aviso ' + crypto.randomUUID()
    let close: (() => Promise<void>) | undefined
    try {
      notifications('stop')
      if (project) {
        await page.goto('/wallet')
        await expect(page.getByText('Ainda não tens bilhetes.')).toBeVisible()
        await page.getByRole('link', { name: 'Comprar bilhetes' }).click()
        await expect(page.getByRole('button', { name: 'Comprar bilhete' })).toBeEnabled()
      }
      close = await publishNotice(request, await operator(request), {
        kind: 'diversion', scopes: [{ kind: 'line', id: trip.line_id }], description,
        starts_at: new Date(Date.now() - 60_000).toISOString(), ends_at: new Date(Date.now() + 120_000).toISOString(),
      })
    } finally { notifications('start') }
    try {
      if (project) await page.goto('/notifications')
      const notice = page.getByRole('list', { name: 'Notificações recebidas' }).getByRole('listitem').filter({ hasText: description })
      await expect(notice).toHaveCount(1, { timeout: 45_000 })
      await notice.getByRole('button', { name: 'Marcar como lida' }).click()
      await expect(notice).toHaveCount(0)
      await page.reload()
      await page.getByRole('link', { name: /^Todas/ }).click()
      await expect(notice).toHaveCount(1)
      await expect(notice.getByRole('button', { name: 'Marcar como lida' })).toHaveCount(0)
      await page.getByRole('link', { name: 'Gerir subscrições' }).click()
      await page.getByRole('link', { name: 'Voltar às notificações' }).click()
      await expect(page.getByRole('link', { name: /^Todas/ })).toHaveAttribute('aria-current', 'page')
      await expect(notice).toHaveCount(1)
    } finally { await close?.() }
  } finally {
    await page.goto('/notifications/subscriptions')
    for (const target of subscribed) {
      const unsubscribe = page.getByRole('button', { name: 'Cancelar subscrição de ' + target, exact: true })
      await unsubscribe.click()
      await expect(unsubscribe).toHaveCount(0)
    }
  }
})
