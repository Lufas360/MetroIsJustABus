import { randomUUID } from 'node:crypto'
import { env } from 'node:process'
import { expect, type APIRequestContext, type APIResponse, type Page } from '@playwright/test'

export { expect, test } from '@playwright/test'

export async function json<T>(response: APIResponse): Promise<T> {
  if (!response.ok()) throw new Error('Fixture request failed with HTTP ' + response.status())
  return response.json()
}

type Credentials = { email: string; password: string }
export const bearer = (token: string) => ({ Authorization: 'Bearer ' + token })
export const requestKey = () => ({ 'Idempotency-Key': randomUUID() })

export async function login(request: APIRequestContext, data: Credentials) {
  return (await json<{ access_token: string }>(await request.post('/api/v1/auth/login', { data }))).access_token
}

export async function passenger(request: APIRequestContext) {
  const account = { email: 'passenger-019-' + randomUUID() + '@example.test', password: randomUUID() }
  await json(await request.post('/api/v1/auth/register', { data: account }))
  return account
}

export async function signIn(page: Page, account: Credentials) {
  await page.getByLabel('Email', { exact: true }).fill(account.email)
  await page.getByLabel('Palavra-passe', { exact: true }).fill(account.password)
  await page.getByRole('button', { name: 'Entrar', exact: true }).click()
}

export const operator = (request: APIRequestContext) => login(request, {
  email: 'operator@metro.test', password: env.PASSENGER_E2E_OPERATOR_PASSWORD ?? 'dev-operator-pass',
})

export const validatorKey = () => env.PASSENGER_E2E_VALIDATOR_KEY ?? 'dev-validator-key-01'
export const lisbonDate = (date: Date) => new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Lisbon' }).format(date)

async function catalogue<T>(read: () => Promise<APIResponse>): Promise<T> {
  let value!: T
  await expect.poll(async () => {
    const response = await read()
    if (response.status() === 503) return false
    value = await json<T>(response)
    return true
  }, { message: 'Compose catalogue readiness', timeout: 30_000 }).toBe(true)
  return value
}

type Call = { stop_id: string; name: string; expected_at: string; arrival_at?: string | null }
type Trip = { planned_trip_id: string; dated_trip_id: string; line_id: string; stop_times: Call[] }

export async function futureJourney(request: APIRequestContext) {
  const lines = await catalogue<{ id: string }[]>(() => request.get('/api/v1/lines'))
  for (const days of [1, 2, 3]) {
    const date = lisbonDate(new Date(Date.now() + days * 86_400_000))
    for (const line of lines) {
      const { trips } = await catalogue<{ trips: Trip[] }>(() => request.get('/api/v1/trips', {
        params: { line: line.id, date },
      }))
      const trip = trips.find(item => item.stop_times.length >= 3 && item.stop_times[0].name !== item.stop_times.at(-1)?.name)
      if (trip) return { date, trip }
    }
  }
  throw new Error('No usable future journey in the Compose timetable')
}

type NoticeInput = {
  kind: 'cancellation' | 'diversion'
  scopes: { kind: 'line' | 'trip' | 'stop'; id: string }[]
  description: string
  starts_at: string
  ends_at: string
}

export async function publishNotice(request: APIRequestContext, token: string, data: NoticeInput) {
  const headers = { ...bearer(token), ...requestKey() }
  const created = await json<{ id: string; version: number }>(await request.post('/api/v1/admin/disruptions', { headers, data }))
  return async () => {
    const response = await request.post('/api/v1/admin/disruptions/' + created.id + '/close', {
      headers: bearer(token), data: { expected_version: created.version },
    })
    expect(response.ok(), 'staff can close its test notice').toBe(true)
  }
}
