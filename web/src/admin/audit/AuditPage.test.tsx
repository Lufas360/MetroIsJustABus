// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import AuditPage from './AuditPage'
import { AdminApiError, type AdminRequest } from '../api'
import type { AuditEntry, AuditResponse } from './api'

afterEach(cleanup)

const first: AuditEntry = {
  id: 8,
  occurred_at: '2026-10-25T01:30:01Z',
  occurred_at_local: '2026-10-25T01:30:01+00:00',
  kind: 'network_item_edited',
  actor: { kind: 'account', id: 'staff-id', role: 'operator' },
  subject: { kind: 'line', id: 'line-1' },
  after: { edit_id: 43, changed_fields: ['name'] },
  address: '198.51.100.23',
}
const earlier: AuditEntry = {
  id: 7,
  occurred_at: '2026-10-25T00:30:01Z',
  occurred_at_local: '2026-10-25T01:30:01+01:00',
  kind: 'sign_in_failed',
  actor: { kind: 'email_fingerprint', id: 'email#opaque' },
}

function fixture() {
  const request = vi.fn<(path: string, options?: { signal?: AbortSignal }) => Promise<AuditResponse>>()
    .mockResolvedValueOnce({ items: [first, earlier], next_cursor: 'cursor+%/=' })
  render(<AuditPage request={request as AdminRequest} />)
  return request
}

function click(name: string) {
  fireEvent.click(screen.getByRole('button', { name }))
}

function filter(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
}

it('renders projections, optional fields and the two Lisbon offsets as text', async () => {
  fixture()
  expect(await screen.findByText(first.occurred_at_local)).toBeTruthy()
  expect(screen.getByText(earlier.occurred_at_local)).toBeTruthy()
  expect(screen.getByText('email_fingerprint · email#opaque')).toBeTruthy()
  expect(screen.getAllByText('Alvo')).toHaveLength(1)
  expect(screen.queryByText(/edit_id/)).toBeNull()
  const details = screen.getByText('Valores da alteração').closest('details')!
  details.open = true
  fireEvent(details, new Event('toggle'))
  expect(await screen.findByText(/edit_id/)).toBeTruthy()
  expect(screen.queryByText('Antes')).toBeNull()
  expect(screen.getByText('198.51.100.23')).toBeTruthy()
})

it('traverses a fixed query with opaque cursors and restarts on refresh or clear', async () => {
  const request = fixture()
  await screen.findByText(first.occurred_at_local)
  request.mockResolvedValueOnce({ items: [first], next_cursor: 'cursor+%/=' })
  filter('Identificador do autor', 'actor+1')
  filter('Identificador do alvo', 'line&1')
  filter('Tipo de evento', 'network_item_edited')
  filter('Desde (inclusive)', '2026-10-05T00:00:00+01:00')
  filter('Até (exclusive)', '2026-10-30T00:00:00+00:00')
  click('Aplicar filtros')
  await screen.findByText(first.occurred_at_local)
  const applied = Object.fromEntries(new URL(request.mock.calls[1][0], 'https://metro.test').searchParams)
  expect(applied).toEqual({ actor: 'actor+1', subject: 'line&1', kind: 'network_item_edited',
    from: '2026-10-05T00:00:00+01:00', to: '2026-10-30T00:00:00+00:00' })

  filter('Identificador do autor', 'unapplied')
  request.mockResolvedValueOnce({ items: [earlier] })
  click('Página seguinte')
  click('Página seguinte')
  await screen.findByText('Página 2')
  expect(request).toHaveBeenCalledTimes(3)
  expect(Object.fromEntries(new URL(request.mock.calls[2][0], 'https://metro.test').searchParams))
    .toEqual({ ...applied, cursor: 'cursor+%/=' })
  expect(screen.queryByText(first.occurred_at_local)).toBeNull()
  expect(screen.getAllByText(earlier.occurred_at_local)).toHaveLength(1)
  expect(screen.queryByRole('button', { name: 'Página seguinte' })).toBeNull()

  request.mockResolvedValueOnce({ items: [{ ...first, id: 9, occurred_at_local: 'Novo registo' }], next_cursor: 'c2' })
  click('Atualizar resultados')
  await screen.findByText('Novo registo')
  expect(request.mock.calls[3][0]).toBe(request.mock.calls[1][0])

  request.mockResolvedValueOnce({ items: [] })
  click('Limpar filtros')
  await screen.findByText('Sem registos para estes filtros.')
  expect(request.mock.calls[4][0]).toBe('/api/v1/admin/audit')
  expect(screen.queryByRole('alert')).toBeNull()
})

it('keeps the previous page after a 503 and retries its exact continuation', async () => {
  const request = fixture()
  await screen.findByText(first.occurred_at_local)
  request.mockRejectedValueOnce(new AdminApiError(503, { message: 'private upstream detail' }))
  click('Página seguinte')
  expect((await screen.findByRole('alert')).textContent).toContain('Não foi possível carregar')
  expect(screen.queryByText('private upstream detail')).toBeNull()
  expect(screen.queryByText('Sem registos para estes filtros.')).toBeNull()
  expect(screen.getByText('Página 1')).toBeTruthy()
  request.mockResolvedValueOnce({ items: [earlier] })
  click('Tentar novamente')
  await screen.findByText('Página 2')
  expect(request.mock.calls[2][0]).toBe(request.mock.calls[1][0])
})

it('keeps rejected input for correction and never substitutes an unfiltered read', async () => {
  const request = fixture()
  await screen.findByText(first.occurred_at_local)
  request.mockRejectedValueOnce(new AdminApiError(422))
  filter('Desde (inclusive)', 'rejected date')
  click('Aplicar filtros')
  expect((await screen.findByRole('alert')).textContent).toContain('A consulta foi recusada')
  expect((screen.getByLabelText('Desde (inclusive)') as HTMLInputElement).value).toBe('rejected date')
  expect(screen.queryByText(first.occurred_at_local)).toBeNull()
  expect(request).toHaveBeenCalledTimes(2)
})

it('discards a late response from a superseded query and purges the 403 view', async () => {
  const request = fixture()
  await screen.findByText(first.occurred_at_local)
  let resolveSlow!: (response: AuditResponse) => void
  request.mockReturnValueOnce(new Promise<AuditResponse>(resolve => { resolveSlow = resolve }))
  click('Página seguinte')
  filter('Identificador do autor', 'new')
  request.mockResolvedValueOnce({ items: [], next_cursor: 'next' })
  click('Aplicar filtros')
  await screen.findByText('Sem registos para estes filtros.')
  expect(request.mock.calls[1][1]?.signal?.aborted).toBe(true)
  await act(async () => resolveSlow({ items: [earlier] }))
  expect(screen.queryByText(earlier.occurred_at_local)).toBeNull()

  request.mockRejectedValueOnce(new AdminApiError(403))
  click('Página seguinte')
  expect((await screen.findByRole('alert')).textContent).toContain('acesso')
  await waitFor(() => expect(screen.queryByRole('region', { name: 'Resultados de auditoria' })).toBeNull())
  expect(screen.queryByLabelText('Identificador do autor')).toBeNull()
})
