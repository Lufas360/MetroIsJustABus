import { bearer, expect, json, login, passenger, requestKey, signIn, test, validatorKey } from './fixtures'

test('shows an accepted validation to the buyer and protects the ticket from other accounts', async ({ page, request, browser }) => {
  const account = await passenger(request)
  const other = await passenger(request)
  await page.goto('/tickets')
  await signIn(page, account)
  let lostResponse = false
  let submissions = 0
  await page.route('**/api/v1/orders', async route => {
    if (route.request().method() !== 'POST') return route.continue()
    submissions++
    if (lostResponse) return route.continue()
    const result = await route.fetch()
    expect(result.ok(), 'purchase reached the server before losing its response').toBe(true)
    lostResponse = true
    await route.abort()
  })
  await page.getByRole('button', { name: 'Comprar bilhete' }).click()
  await expect(page.getByText(/Não foi possível confirmar a compra/)).toBeVisible()
  await page.getByRole('button', { name: 'Consultar estado' }).click()
  await page.getByRole('link', { name: 'Ver bilhete comprado' }).click()
  await expect(page).toHaveURL(/\/wallet\/[^/]+$/)
  const ticketPath = '/api/v1' + new URL(page.url()).pathname.replace('/wallet/', '/tickets/')
  const headers = bearer(await login(request, account))
  expect(lostResponse).toBe(true)
  expect(submissions).toBe(1)
  const tickets = await json<{ ticket_id: string }[]>(await request.get('/api/v1/tickets', { headers }))
  expect(tickets).toHaveLength(1)
  const { token } = await json<{ token: string }>(await request.get(ticketPath + '/qr', { headers }))
  const scan = await json<{ result: string }>(await request.post('/api/v1/validations', {
    headers: { ...requestKey(), 'X-Device-Key': validatorKey() }, data: { token },
  }))
  expect(scan.result).toBe('accepted')
  await expect(page.getByRole('img', { name: 'Código QR do bilhete' })).toBeVisible()
  await page.getByRole('button', { name: 'Consultar validações' }).click()
  await expect(page.getByRole('list', { name: 'Validações do bilhete' })).toContainText('Aceite')
  const foreign = await browser.newContext()
  try {
    const outsider = await foreign.newPage()
    await outsider.goto(page.url())
    await signIn(outsider, other)
    await expect(outsider.getByText('Bilhete indisponível.')).toBeVisible()
    await expect(outsider.getByRole('button', { name: 'Consultar validações' })).toHaveCount(0)
    await outsider.goto(new URL('/wallet/not-a-ticket', page.url()).href)
    await expect(outsider.getByText('Bilhete indisponível.')).toBeVisible()
  } finally {
    await foreign.close()
  }
  await page.goto('/tickets')
  await page.getByLabel('Produto').selectOption('monthly-pass')
  await page.getByRole('button', { name: 'Comprar bilhete' }).click()
  await page.getByRole('link', { name: 'Ver bilhete comprado' }).click()
  await expect(page.getByText('Renovação automática ativa')).toBeVisible()
  await page.getByRole('button', { name: 'Cancelar renovação' }).click()
  await expect(page.getByText('Renovação desativada')).toBeVisible()
})
