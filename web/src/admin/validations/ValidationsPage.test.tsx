// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { AdminApiError, type AdminRequest } from '../api'
import ValidationsPage from './ValidationsPage'

const stats = { journeys: 412, first: 380, transfer: 32, rescan: 57, rejected: { expired: 11, used: 2, invalid: 3, unknown: 1 } }
const item = { id: 2211, occurred_at: '2026-07-01T22:30:00Z', kind: 'rejected', outcome: 'rejected', reason: 'expired',
  ticket_id: 'ticket-a', validator_id: 'validator-01', bus_id: 'bus-01' }
const request = vi.fn<(path: string) => Promise<unknown>>()
const queries = (stats: boolean) => request.mock.calls.map(([path]) => new URL(path, 'https://metro.test'))
  .filter(url => url.pathname.endsWith('/stats') === stats).map(url => Object.fromEntries(url.searchParams))

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-07-01T10:00:00Z') })
  request.mockImplementation(async path => path.includes('/stats') ? stats : { items: [item], next_cursor: 'c+1' })
})
afterEach(() => { cleanup(); request.mockReset(); vi.useRealTimers() })
const open = () => render(<ValidationsPage request={request as AdminRequest} />)
const set = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })

it('shows today in Lisbon: totals by outcome and the history with its reason', async () => {
  open()
  expect(await screen.findByText('412')).toBeTruthy()
  expect(screen.getByText('Recusada: expirado', { selector: 'td' })).toBeTruthy()
  expect(screen.getByText(/23:30/)).toBeTruthy()
  const today = { from: '2026-06-30T23:00:00.000Z', to: '2026-07-01T23:00:00.000Z' }
  expect(queries(true)).toEqual([today])
  expect(queries(false)).toEqual([today])
})

it('applies filters to the history, keeps them while paging and can go back', async () => {
  open()
  await screen.findByText('412')
  set('Resultado', 'reason:used')
  set('Autocarro', 'bus-02')
  set('Identificador do bilhete', 'abc')
  fireEvent.click(screen.getByText('Consultar'))
  await waitFor(() => expect(queries(false).at(-1)).toMatchObject({ reason: 'used', bus_id: 'bus-02', ticket_id: 'abc' }))
  await screen.findByText('bus-01')
  fireEvent.click(screen.getByText('Página seguinte'))
  await waitFor(() => expect(queries(false).at(-1)).toMatchObject({ reason: 'used', bus_id: 'bus-02', cursor: 'c+1' }))
  fireEvent.click(await screen.findByText('Página anterior'))
  await waitFor(() => expect(queries(false).at(-1)).not.toHaveProperty('cursor'))
  expect(queries(true).every(query => !('reason' in query))).toBe(true)
})

it('refuses a period over 31 days or reversed without asking the server', async () => {
  open()
  await screen.findByText('412')
  const calls = request.mock.calls.length
  set('De', '2026-06-01')
  set('Até (inclusive)', '2026-07-02')
  fireEvent.click(screen.getByText('Consultar'))
  expect(screen.getByRole('alert').textContent).toContain('31 dias')
  set('Até (inclusive)', '2026-05-30')
  fireEvent.click(screen.getByText('Consultar'))
  expect(screen.getByRole('alert').textContent).toContain('anterior')
  expect(request.mock.calls.length).toBe(calls)
  set('Até (inclusive)', '2026-07-01')
  fireEvent.click(screen.getByText('Consultar'))
  await waitFor(() => expect(queries(true).at(-1)).toEqual({ from: '2026-05-31T23:00:00.000Z', to: '2026-07-01T23:00:00.000Z' }))
})

it('keeps loaded rows when a refresh fails and drops them when access is refused', async () => {
  open()
  await screen.findByText('bus-01')
  request.mockRejectedValue(new AdminApiError(503))
  fireEvent.click(screen.getByText('Atualizar'))
  expect(await screen.findAllByRole('alert')).toHaveLength(2)
  expect(screen.getByText('bus-01')).toBeTruthy()
  request.mockRejectedValue(new AdminApiError(403))
  fireEvent.click(screen.getByText('Atualizar'))
  await waitFor(() => expect(screen.queryByText('bus-01')).toBeNull())
  expect(screen.queryByText('412')).toBeNull()
})
