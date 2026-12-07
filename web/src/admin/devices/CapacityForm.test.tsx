// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { AdminRequest, AdminRequestOptions } from '../api'
import DevicesPage from './DevicesPage'

afterEach(cleanup)

it('changes the capacity of a bus and shows the values read back; a validator has none', async () => {
  let bus = { id: 'bus-01', name: 'Bus', device_type: 'bus', disabled: false, keys: [], capacity: 136, seated: 54 }
  const validator = { id: 'validator-01', name: 'Validator', device_type: 'validator', disabled: false, keys: [], bus_id: 'bus-01' }
  const request = vi.fn(async (_path: string, options?: AdminRequestOptions) => {
    if (options?.method === 'PUT') bus = { ...bus, ...(options.body as object) }
    return [bus, validator]
  })
  render(<DevicesPage request={request as unknown as AdminRequest} issued={null} setIssued={() => {}} />)
  await screen.findByText('Lotação: 136 passageiros, 54 sentados')
  expect(screen.getAllByLabelText('Lotação total')).toHaveLength(1)
  expect((screen.getByText('Guardar lotação') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(screen.getByLabelText('Lotação total'), { target: { value: '100' } })
  fireEvent.change(screen.getByLabelText('Lugares sentados'), { target: { value: '40' } })
  fireEvent.click(screen.getByText('Guardar lotação'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('/api/v1/admin/devices/bus-01/capacity',
    expect.objectContaining({ method: 'PUT', body: { capacity: 100, seated: 40 } })))
  expect(await screen.findByText('Lotação: 100 passageiros, 40 sentados')).toBeTruthy()
})
