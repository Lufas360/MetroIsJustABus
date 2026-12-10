// @vitest-environment jsdom

import { lisbonCivilTimestamp } from '../../lisbonTime'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DisruptionsPage, DISRUPTIONS_PATH } from './DisruptionsPage'
import { instantMicros, type AdminRequest, type StaffDetail, type StaffList } from './api'

const endpoint = '/api/v1/admin/disruptions'
const original: StaffDetail = {
  id: '00000000-0000-0000-0000-000000000001', version: 1, kind: 'delay', status: 'active',
  origin: 'automatic', source: 'telemetry', description: 'First disruption',
  scopes: [{ kind: 'trip', id: 'S1-out.wd.1' }],
  starts_at: '2026-07-01T09:00:00.123456Z', starts_local: '2026-07-01T10:00:00+01:00',
  ends_at: null, ends_local: null, dated_trip_id: 'S1-out.wd.1@2026-07-01',
  delay_seconds: 321, close_pending_since: null, close_cause: null, replaced_by: null,
  operator_controlled: false, created_at: '2026-07-01T09:00:00Z', updated_at: '2026-07-01T09:00:00Z',
  history: [{ occurred_at: '2026-07-01T09:00:00Z', cause: 'delay_feed', actor_id: null,
    published: false, before: null, after: { description: 'Observed delay' } }],
}
const newer = { ...original, id: '00000000-0000-0000-0000-000000000002', description: 'Newer disruption' }
const staffList = (items = [original], cursor: string | null = null, lag = false): StaffList => ({
  items, next_cursor: cursor,
  processing: { may_be_out_of_date: lag, last_pass_at: null, last_entry_at: null, oldest_pending_at: null },
})
const formInput = {
  kind: 'delay', description: 'Notice for two scopes', starts_at: '2026-10-25T01:15:00+01:00',
  ends_at: '2026-10-25T01:15:00+00:00', scopes: [{ kind: 'line', id: 'U1' }, { kind: 'stop', id: 'A/B' }],
}
const failure = (status: number, error: string, message: string, extra?: object) =>
  Object.assign(new Error(message), { status, code: error, body: { error, message, ...extra } })

type Options = Parameters<AdminRequest>[1]
function requests(handler: (path: string, options: Options) => unknown) {
  return vi.fn(async (path: string, options?: Options): Promise<unknown> => {
    if (path === '/api/v1/lines') return [{ id: 'U1', name: 'Line U1' }]
    if (path === '/api/v1/stops') return [{ id: 'A/B', name: 'Stop A/B' }]
    return handler(path, options)
  })
}

function open(request: ReturnType<typeof requests>, id?: string) {
  return render(<MemoryRouter initialEntries={[id ? `${DISRUPTIONS_PATH}?id=${id}` : DISRUPTIONS_PATH]}>
    <DisruptionsPage request={request as AdminRequest} />
  </MemoryRouter>)
}

function click(name: string) { fireEvent.click(screen.getByRole('button', { name })) }
function input(name: string, value: string) { fireEvent.change(screen.getByLabelText(name, { exact: true }), { target: { value } }) }
const detail = () => within(screen.getByRole('region', { name: 'Disruption detail' }))

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej })
  return { promise, resolve, reject }
}

function fillCreate() {
  click('New disruption')
  input('Description', formInput.description)
  input('Starts at', formInput.starts_at)
  input('Ends at (optional)', formInput.ends_at)
  input('Line ID', 'U1')
  click('Add scope')
  input('Scope 2 type', 'stop')
  input('Stop ID', 'A/B')
}

afterEach(cleanup)

describe('staff disruption discovery', () => {
  it('distinguishes outage from worker lag and pages using the unchanged opaque cursor and filters', async () => {
    let first = true
    const request = requests((path) => {
      if (first) { first = false; throw failure(503, 'database_unavailable', 'Store unavailable') }
      if (path === endpoint) return staffList([original], 'opaque+/=', true)
      if (path === `${endpoint}/${newer.id}`) return newer
      return new URL(path, 'https://test.example').searchParams.has('cursor')
        ? staffList([newer]) : staffList([original], 'opaque+/=')
    })
    open(request)
    expect(await screen.findByText('Store unavailable')).toBeTruthy()
    expect(screen.queryByText(/processing is behind/)).toBeNull()
    click('Retry list')
    expect(await screen.findByText(/processing is behind/)).toBeTruthy()
    input('Origin', 'automatic')
    input('Scope type', 'stop')
    input('Scope ID', 'A/B')
    click('Apply filters')
    await screen.findByRole('link', { name: 'First disruption' })
    click('Next page')
    fireEvent.click(await screen.findByRole('link', { name: 'Newer disruption' }))
    expect(await detail().findByText(/No publication recorded/)).toBeTruthy()
    expect(request).toHaveBeenCalledWith(
      `${endpoint}?origin=automatic&scope_kind=stop&scope_id=A%2FB&cursor=opaque%2B%2F%3D`,
      { signal: expect.any(AbortSignal) },
    )
    click('Previous page')
    expect(await screen.findByRole('link', { name: 'First disruption' })).toBeTruthy()
  })

  it('ignores a late response from a superseded list query', async () => {
    const old = deferred<StaffList>()
    const request = requests((path) => path === endpoint ? old.promise : staffList([newer]))
    open(request)
    input('Status', 'active')
    click('Apply filters')
    await screen.findByRole('link', { name: 'Newer disruption' })
    await act(async () => old.resolve(staffList()))
    expect(request.mock.calls[0][1]?.signal?.aborted).toBe(true)
    expect(screen.queryByText(original.description)).toBeNull()
  })

  it.each([401, 403])('purges restricted results and drafts on HTTP %s, even with a late detail response', async (status) => {
    const late = deferred<StaffDetail>()
    const request = requests((path) => {
      if (path === endpoint) return staffList()
      if (path === `${endpoint}/${original.id}`) return late.promise
      throw failure(status, status === 401 ? 'unauthenticated' : 'forbidden', 'Denied')
    })
    open(request, original.id)
    await screen.findByRole('link', { name: original.description })
    fillCreate()
    input('Origin', 'automatic')
    click('Apply filters')
    await screen.findByRole('alert')
    await act(async () => late.resolve(original))
    expect(screen.queryByRole('link', { name: original.description })).toBeNull()
    expect(screen.queryByLabelText('Description')).toBeNull()
    expect(screen.queryByRole('region', { name: 'Disruption detail' })).toBeNull()
    expect(request.mock.calls.find(([path]) => path.endsWith(original.id))?.[1]?.signal?.aborted).toBe(true)
  })
})

describe('create intent', () => {
  it('freezes body and key across a lost response and gates duplicate clicks', async () => {
    const inFlight = deferred<StaffDetail>()
    const applied = { ...original, ...formInput, origin: 'operator', source: 'operator' } as StaffDetail
    const writes: Options[] = []
    const request = requests((path, options) => {
      if (options?.method === 'POST') {
        writes.push(options)
        return writes.length === 1 ? inFlight.promise : applied
      }
      return path === endpoint ? staffList() : applied
    })
    open(request)
    fillCreate()
    const button = screen.getByRole('button', { name: 'Create disruption' })
    act(() => { button.click(); button.click() })
    expect(writes).toHaveLength(1)
    await act(async () => inFlight.reject(new TypeError('Response lost')))
    expect(await screen.findByText(/outcome of this creation is unknown/)).toBeTruthy()
    expect((screen.getByLabelText('Description') as HTMLTextAreaElement).matches(':disabled')).toBe(true)
    click('Retry original create')
    await screen.findByText('Disruption confirmed.')
    expect(writes).toHaveLength(2)
    expect(writes[0]?.body).toEqual(formInput)
    expect(writes[1]?.body).toBe(writes[0]?.body)
    expect(writes[0]?.headers?.['Idempotency-Key']).toMatch(/^[a-f0-9-]{36}$/)
    expect(writes[1]?.headers).toEqual(writes[0]?.headers)
    const loadedDetail = await screen.findByRole('region', { name: 'Disruption detail' })
    expect(await within(loadedDetail).findByText(formInput.description)).toBeTruthy()
  })

  it('requires explicit list reconciliation for a key conflict and retains the draft', async () => {
    const request = requests((_path, options) => {
      if (options?.method === 'POST') throw failure(409, 'idempotency_conflict', 'Key already used')
      return staffList()
    })
    open(request)
    fillCreate()
    click('Create disruption')
    await screen.findByText(/already associated with a different request/)
    expect(screen.queryByRole('button', { name: 'Retry original create' })).toBeNull()
    click('Refresh staff list for reconciliation')
    fireEvent.click(await screen.findByRole('button', { name: /I checked the list and detail/ }))
    expect((screen.getByLabelText('Description') as HTMLTextAreaElement).value).toBe(formInput.description)
    expect(request.mock.calls.filter(([, options]) => options?.method === 'POST')).toHaveLength(1)
  })

  it('refuses duplicate scopes or an inverted period and keeps input after backend validation', async () => {
    const request = requests((_path, options) => {
      if (options?.method === 'POST') throw failure(422, 'invalid_request', 'no stop A/B in service')
      return staffList()
    })
    open(request)
    fillCreate()
    input('Ends at (optional)', '2026-10-25T01:14:00+01:00')
    click('Create disruption')
    expect(screen.getByText('The end must be after the start.')).toBeTruthy()
    input('Ends at (optional)', formInput.ends_at)
    input('Scope 2 type', 'line')
    const lines = screen.getAllByLabelText('Line ID')
    fireEvent.change(lines[1], { target: { value: 'U1' } })
    click('Create disruption')
    expect(screen.getByText('Each scope must be unique.')).toBeTruthy()
    expect(request.mock.calls.filter(([, options]) => options?.method === 'POST')).toHaveLength(0)
    input('Scope 2 type', 'stop')
    input('Stop ID', 'A/B')
    click('Create disruption')
    expect(await screen.findByText('no stop A/B in service')).toBeTruthy()
    expect((screen.getByLabelText('Stop ID') as HTMLInputElement).value).toBe('A/B')
  })

  it('suggests the planned rather than dated trip ID and accepts direct IDs', async () => {
    const request = requests((path) => {
      if (path.startsWith('/api/v1/trips?')) return {
        trips: [{ planned_trip_id: 'S1-out.wd.1', dated_trip_id: 'S1-out.wd.1@2026-07-01' }],
      }
      return staffList()
    })
    open(request)
    click('New disruption')
    input('Scope 1 type', 'trip')
    input('Trip line ID', 'U/1')
    input('Service date', '2026-07-01')
    click('Find trips')
    await screen.findByText(/Planned trip IDs are available/)
    const trip = screen.getByLabelText('Trip ID') as HTMLInputElement
    expect(trip.list?.options[0].value).toBe('S1-out.wd.1')
    input('Trip ID', 'known-but-not-listed')
    expect(trip.value).toBe('known-but-not-listed')
    expect(request).toHaveBeenCalledWith('/api/v1/trips?line=U%2F1&date=2026-07-01', { signal: expect.any(AbortSignal) })
  })
})

describe('versioned staff changes', () => {
  it('keeps the edit draft, compares the reloaded version and applies takeover using that version after review', async () => {
    let record = original
    const request = requests((path, options) => {
      if (options?.method === 'PUT') {
        if (record.version === 1) {
          record = { ...original, version: 2, description: 'Concurrent description' }
          throw failure(409, 'version_conflict', 'Disruption changed', { current: record })
        }
        record = { ...record, version: 3, description: 'Staff edit', source: 'operator', operator_controlled: true }
        return record
      }
      return path === endpoint ? staffList([record]) : record
    })
    open(request, original.id)
    fireEvent.click(await detail().findByRole('button', { name: 'Edit' }))
    input('Description', 'Staff edit')
    click('Save change')
    await detail().findByText('Concurrent description')
    const review = await detail().findByRole('button', { name: 'Use this version for the next action' })
    expect((screen.getByLabelText('Description') as HTMLTextAreaElement).value).toBe('Staff edit')
    expect(screen.getByRole('button', { name: 'Save change' }).matches(':disabled')).toBe(true)
    expect(request.mock.calls.filter(([, options]) => options?.method === 'PUT')).toHaveLength(1)
    fireEvent.click(review)
    click('Save change')
    expect(await detail().findByText('operator · operator controlled')).toBeTruthy()
    expect(detail().getByText('automatic')).toBeTruthy()
    const edits = request.mock.calls.filter(([, options]) => options?.method === 'PUT')
    expect(edits.map(([, options]) => options?.body)).toEqual([1, 2].map((expected_version) => expect.objectContaining({
      description: 'Staff edit', expected_version, starts_at: '2026-07-01T10:00:00.123456+01:00',
    })))
  })

  it('treats a close timeout as unknown, uses detail to reconcile a no-op, then explicitly reopens and finally dismisses', async () => {
    let record = original
    const request = requests((path, options) => {
      if (path.endsWith('/close')) {
        record = { ...record, status: 'closed', version: 2,
          ends_at: '2026-07-01T10:00:00Z', ends_local: '2026-07-01T11:00:00+01:00' }
        throw failure(504, 'timeout', 'Gateway timeout')
      }
      if (path.endsWith('/dismiss')) {
        record = { ...record, status: 'dismissed', version: 4 }
        return record
      }
      if (options?.method === 'PUT') {
        record = { ...record, status: 'active', version: 3 }
        return record
      }
      return path === endpoint ? staffList([record]) : record
    })
    open(request, original.id)
    fireEvent.click(await detail().findByRole('button', { name: 'Close' }))
    click('Confirm closure')
    await screen.findByText(/outcome of this change is unknown/)
    click('Check latest detail')
    expect(await screen.findByText(/reflects your requested change/)).toBeTruthy()
    click('Finish reconciliation')
    expect(detail().queryByRole('button', { name: 'Close' })).toBeNull()
    click('Edit')
    fireEvent.click(screen.getByLabelText('Reactivate this disruption'))
    expect(await screen.findByText(/Set an end time in the future or clear the end time/)).toBeTruthy()
    input('Ends at (optional)', '')
    click('Save change')
    await detail().findByText('active · version 3')
    click('Dismiss')
    click('Confirm dismissal')
    expect(await detail().findByText('Dismissal is permanent.')).toBeTruthy()
    expect(detail().queryByRole('button', { name: 'Edit' })).toBeNull()
    expect(request.mock.calls.filter(([path]) => path.endsWith('/close'))).toHaveLength(1)
    expect(request).toHaveBeenCalledWith(`${endpoint}/${original.id}`, expect.objectContaining({
      method: 'PUT', body: expect.objectContaining({ expected_version: 2, status: 'active' }),
    }))
    expect(request).toHaveBeenCalledWith(`${endpoint}/${original.id}/dismiss`, expect.objectContaining({
      method: 'POST', body: { expected_version: 3 },
    }))
  })

  it('preserves the rejected reactivation and links using the newer ID', async () => {
    const closed = { ...original, status: 'closed' } as const
    const request = requests((path, options) => {
      if (options?.method === 'PUT') throw failure(409, 'automatic_already_open', 'A newer record is open.', { newer_id: newer.id })
      if (path === endpoint) return staffList([closed, newer])
      return path.endsWith(newer.id) ? newer : closed
    })
    open(request, original.id)
    fireEvent.click(await detail().findByRole('button', { name: 'Edit' }))
    fireEvent.click(screen.getByLabelText('Reactivate this disruption'))
    click('Save change')
    fireEvent.click(await detail().findByRole('link', { name: 'Open newer disruption' }))
    expect(await detail().findByText(newer.description)).toBeTruthy()
  })

  it('ignores a late create success after the guarded session unmounts', async () => {
    const pending = deferred<StaffDetail>()
    const request = requests((_path, options) => options?.method === 'POST' ? pending.promise : staffList())
    const view = open(request)
    fillCreate()
    click('Create disruption')
    await waitFor(() => expect(request.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(true))
    view.unmount()
    await act(async () => pending.resolve(original))
    expect(request.mock.calls.find(([, options]) => options?.method === 'POST')?.[1]?.signal?.aborted).toBe(true)
    expect(request.mock.calls.some(([path]) => path.endsWith(original.id))).toBe(false)
  })
})

it('preserves explicit offsets and truncates instants at stored microsecond precision', () => {
  expect(instantMicros('2026-10-25T01:15:00.123456789+01:00')).toBe(instantMicros('2026-10-25T00:15:00.123456Z'))
  expect(instantMicros('2026-10-25T01:15:00+01:00')).not.toBe(instantMicros('2026-10-25T01:15:00Z'))
  expect(instantMicros('2026-02-30T12:00:00Z')).toBeNull()
  expect(instantMicros('2026-10-25T01:15:00')).toBeNull()
})

it('normalizes Lisbon day, month and clock time for the disruption API', () => {
  expect(lisbonCivilTimestamp('09/12 22:30', '2026')).toBe('2026-12-09T22:30:00Z')
  expect(lisbonCivilTimestamp('01/07 10:00', '2026')).toBe('2026-07-01T10:00:00+01:00')
  expect(lisbonCivilTimestamp('1/1/2027 0:05', '2026')).toBe('2027-01-01T00:05:00Z')
  expect(lisbonCivilTimestamp('31/02 10:00', '2026')).toBeNull()
  expect(lisbonCivilTimestamp('29/03 01:30', '2026')).toBeNull()
  expect(lisbonCivilTimestamp('25/10 01:30', '2026')).toBeNull()
})

it('sends normalized timestamps after entering dates in the admin form', async () => {
  const submitted = { ...formInput, starts_at: '2026-07-01T10:00:00+01:00', ends_at: '2026-07-01T11:00:00+01:00' }
  const request = requests((_path, options) => options?.method === 'POST'
    ? { ...original, ...submitted, origin: 'operator', source: 'operator' }
    : staffList())
  open(request)
  fillCreate()
  input('Starts at', '01/07/2026 10:00')
  input('Ends at (optional)', '01/07/2026 11:00')
  click('Create disruption')
  await screen.findByText('Disruption confirmed.')
  expect(request.mock.calls.find(([, options]) => options?.method === 'POST')?.[1]?.body).toEqual(submitted)
})
