// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { AdminApiError, type AdminRequest, type AdminRequestOptions } from '../api'
import TicketsPage from './TicketsPage'
import { eurosInput, parseEuros } from './api'

const single = { id: 'single-ride', name: 'Single ride', price_cents: 150, currency: 'EUR', kind: 'single_ride', period_days: null, active: true }
const ticket = { ticket_id: '0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11', order_id: 'o', account_id: 'a', ticket_type_id: 'monthly-pass',
  issued_at: '2026-12-01T10:00:00Z', valid_until: '2027-01-01T10:00:00Z', first_validated_at: null, voided_at: null, renewing: true }

const request = vi.fn<(path: string, options?: AdminRequestOptions) => Promise<unknown>>()
beforeEach(() => {
  request.mockImplementation(async path => path.endsWith('/search') ? { items: [ticket], more: false }
    : path.endsWith('/void') ? { ...ticket, voided_at: '2026-12-07T10:00:00Z', renewing: false } : [single])
})
afterEach(() => { cleanup(); request.mockReset(); vi.restoreAllMocks() })

const open = async () => {
  render(<TicketsPage request={request as AdminRequest} />)
  await screen.findByText('1,50 €')
}
const writes = () => request.mock.calls.filter(([, options]) => options?.method !== undefined)
const set = (scope: HTMLElement, label: string, value: string) =>
  fireEvent.change(within(scope).getByLabelText(label), { target: { value } })
const find = (text: string) => {
  fireEvent.change(screen.getByLabelText('Identificador do bilhete ou email'), { target: { value: text } })
  fireEvent.click(screen.getByText('Procurar'))
}

it('reads euros exactly and refuses what is not a price', () => {
  expect(['1,50', '1.5', '2', ' 0,07 ', '19,99', '1234567,89'].map(parseEuros)).toEqual([150, 150, 200, 7, 1999, 123456789])
  expect(['', '0', '0,00', '-1', '1,505', '1e3', 'abc', '1.000,00'].map(parseEuros)).toEqual(Array(8).fill(null))
  expect([7, 150, 1999].map(eurosInput)).toEqual(['0,07', '1,50', '19,99'])
})

it('edits name, price and sale state, and keeps the form with the reason when refused', async () => {
  await open()
  fireEvent.click(screen.getByLabelText('Editar Single ride', { selector: 'button' }))
  const form = screen.getByRole('form', { name: 'Editar Single ride' })
  set(form, 'Preço (€)', 'grátis')
  fireEvent.click(within(form).getByText('Guardar alterações'))
  expect(within(form).getByRole('alert').textContent).toContain('1,50')
  expect(writes()).toHaveLength(0)

  set(form, 'Preço (€)', '1,80')
  set(form, 'Estado', 'off')
  request.mockRejectedValueOnce(new TypeError('network'))
  fireEvent.click(within(form).getByText('Guardar alterações'))
  await waitFor(() => expect(within(form).getByRole('alert').textContent).toContain('repetir'))
  fireEvent.click(within(form).getByText('Guardar alterações'))
  await waitFor(() => expect(screen.queryByRole('form', { name: 'Editar Single ride' })).toBeNull())
  for (const [path, options] of writes()) {
    expect(path).toBe('/api/v1/admin/ticket-types/single-ride')
    expect(options).toMatchObject({ method: 'PUT', body: { name: 'Single ride', price_cents: 180, active: false } })
  }
  expect(writes()).toHaveLength(2)
})

it('creates a pass of days with its length and reports an id already used', async () => {
  await open()
  const form = screen.getByLabelText('Criar tipo de bilhete')
  set(form, 'Identificador', '7-day-pass')
  set(form, 'Nome', '7-day pass')
  set(form, 'Preço (€)', '12')
  set(form, 'Tipo', 'pass_days')
  set(form, 'Dias de validade', '7')
  request.mockRejectedValueOnce(new AdminApiError(409, { error: 'ticket_type_exists' }))
  fireEvent.click(within(form).getByText('Criar tipo'))
  expect((await within(form).findByRole('alert')).textContent).toContain('Já existe')
  expect(writes()[0][1]?.body).toEqual({ id: '7-day-pass', name: '7-day pass', price_cents: 1200, kind: 'pass_days', period_days: 7 })
})

it('searches by email in the body, never in the address, or by ticket id', async () => {
  await open()
  find('rider@example.com')
  await screen.findByText(ticket.ticket_id)
  find(ticket.ticket_id)
  await waitFor(() => expect(writes()).toHaveLength(2))
  expect(writes().map(([path]) => path)).toEqual(Array(2).fill('/api/v1/admin/tickets/search'))
  expect(writes().map(([, options]) => options?.body)).toEqual([{ email: 'rider@example.com' }, { ticket_id: ticket.ticket_id }])
  find('half-an-id')
  expect(screen.getByRole('alert').textContent).toContain('identificador completo')
  expect(writes()).toHaveLength(2)
})

it('voids only after confirmation, says renewal ends, and shows the voided ticket', async () => {
  const confirm = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  await open()
  find('rider@example.com')
  const button = await screen.findByLabelText(`Anular ${ticket.ticket_id}`)
  fireEvent.click(button)
  expect(confirm.mock.calls[0][0]).toContain('renovação automática')
  expect(writes()).toHaveLength(1)
  fireEvent.click(button)
  await screen.findByText(/Anulado em/)
  expect(writes()[1][0]).toBe(`/api/v1/admin/tickets/${ticket.ticket_id}/void`)
  expect(screen.queryByLabelText(`Anular ${ticket.ticket_id}`)).toBeNull()
})
