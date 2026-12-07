// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { NetworkPage } from './NetworkPage'
import type { AdminRequest } from './api'

type Options = Parameters<AdminRequest>[1]
const base = '/api/v1/admin'
const line = {id: 'L1', name: 'Line One', code: 'L1', origin: 'staff', in_service: true, color: '#347abc', version: 1}
const stop = {id: 'A', name: 'Station A', origin: 'staff', in_service: false, lat: 40, lon: -8, version: 4}
const variant = {id: 'V1', line_id: 'L1', direction: 'outbound', origin: 'staff', in_service: true}
const timetable = {id: 'T1', line_id: 'L1', origin: 'staff', in_service: true, day_type: 'saturday', kind: 'derived', valid_from: '2035-01-01', version: 1}
const trip = {id: 'P1', timetable_id: 'T1', variant_id: 'V1', origin: 'staff', in_service: true, version: 2,
  stop_times: [
    {position: 1, departure_local_time: '24:00:00', arrival_local_time: null},
    {position: 2, departure_local_time: '24:10:00', arrival_local_time: '24:09:00'},
  ]}
const context = {line_id: 'L1', line_code: 'L1', line_name: 'Line One'}
const schedule = {...context, timetable_kind: 'derived', day_type: 'saturday'}
const page = (items: unknown[] = [], next_cursor: string | null = null) => ({items, next_cursor})

function rejected(status: number, code: string, message: string, extra?: Record<string, unknown>) {
  return Object.assign(new Error(message), {status, code, body: {error: code, message, ...extra}})
}

function host(handler: (path: string, options?: Options) => unknown | Promise<unknown>) {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
    snapshot_date: '2026-11-09', attributions: ['Network fixture source'],
  }))))
  const calls = vi.fn(async (path: string, options?: Options) => handler(path, options))
  const request: AdminRequest = async <T,>(path: string, options?: Options) => await calls(path, options) as T
  render(<NetworkPage request={request} />)
  return calls
}
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole('button', {name}))
const change = (label: string, value: string) => {
  const active = screen.getAllByLabelText(label).find((element) => !element.closest('[hidden]'))
  if (!active) throw new Error(`No visible input for ${label}`)
  fireEvent.change(active, {target: {value}})
}
const editor = () => within(screen.getByRole('region', {name: 'Record editor'}))
const result = (name: RegExp) => within(screen.getByRole('region', {name: 'Search results'})).findByRole('button', {name})
const isWrite = (options?: Options) => options?.method === 'POST' || options?.method === 'PUT'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('staff search and versioned network editing (FR-36, FR-43)', () => {
  it('browses complete summaries for all collections and opens retained detail without an ID lookup', async () => {
    host((path) => {
      if (path === base + '/lines') return page([{id: line.id, code: line.code, name: line.name, origin: 'staff', in_service: true}])
      if (path === base + '/stops') return page([{id: stop.id, name: stop.name, origin: 'staff', in_service: false}])
      if (path === base + '/variants') return page([{...variant, ...context}])
      if (path === base + '/timetables') return page([{...schedule, id: timetable.id, origin: 'staff', in_service: true, valid_from: timetable.valid_from}])
      if (path === base + '/trips') return page([{...schedule, id: trip.id, origin: 'staff', in_service: true, timetable_id: 'T1', variant_id: 'V1'}])
      if (path === base + '/stops/A') return stop
      throw new Error(path)
    })
    expect(await result(/L1.*Line One/)).toBeTruthy()
    change('Record type', 'stops')
    fireEvent.click(await result(/Station A.*Retired/))
    expect(await editor().findByText(/Retired.*version 4/)).toBeTruthy()
    expect((editor().getByLabelText('Name') as HTMLInputElement).disabled || editor().getByLabelText('Name').matches(':disabled')).toBe(true)
    change('Record type', 'variants')
    expect(await result(/V1.*outbound/)).toBeTruthy()
    change('Record type', 'timetables')
    expect(await result(/T1.*derived.*Saturday.*2035-01-01/)).toBeTruthy()
    change('Record type', 'trips')
    expect(await result(/P1.*derived.*Saturday.*V1.*T1/)).toBeTruthy()
    expect(await screen.findByText('Network fixture source')).toBeTruthy()
  })

  it('uses the same cursor on retry, deduplicates results and discards a late page after filtering', async () => {
    let callsForCursor = 0
    let finish!: (value: unknown) => void
    const late = new Promise((resolve) => { finish = resolve })
    const summary = {id: 'L1', code: 'L1', name: 'Line One', in_service: true, origin: 'staff'}
    const calls = host((path) => {
      if (path === `${base}/lines?cursor=more`) {
        callsForCursor++
        if (callsForCursor === 1) throw rejected(503, 'database_unavailable', 'Down')
        return page([summary, {...summary, id: 'L2', code: 'L2'}], 'late')
      }
      if (path === `${base}/lines?cursor=late`) return late
      if (path === `${base}/lines?status=retired`) return page()
      return page([summary], 'more')
    })
    expect(await result(/L1.*Line One/)).toBeTruthy()
    click('Load more')
    expect(await screen.findByText('Network storage is temporarily unavailable.')).toBeTruthy()
    click('Retry search')
    expect(await result(/L2.*Line One/)).toBeTruthy()
    expect(screen.getAllByRole('button', {name: /L1.*Line One/})).toHaveLength(1)
    click('Load more')
    change('Service status', 'retired')
    click('Search')
    expect(await screen.findByText('No matching lines.')).toBeTruthy()
    await act(async () => finish(page([{...summary, id: 'late-id'}])))
    expect(screen.queryByText('late-id')).toBeNull()
    expect(calls.mock.calls.find(([path]) => path.endsWith('cursor=late'))?.[1]?.signal?.aborted).toBe(true)
    expect(callsForCursor).toBe(2)
  })

  it('submits structured schedule filters and distinguishes invalid query, unloaded dataset and missing detail', async () => {
    const calls = host((path) => {
      if (path === base + '/trips') throw rejected(503, 'network_not_loaded', 'No snapshot')
      if (path === base + '/trips/P1') throw rejected(404, 'not_found', 'Trip is missing')
      if (path.includes('q=invalid')) throw rejected(400, 'invalid_query', 'Invalid query')
      if (path.includes('timetable_kind=derived')) return page([{...schedule, id: 'P1', origin: 'staff', in_service: true, timetable_id: 'T1', variant_id: 'V1'}])
      return page()
    })
    change('Record type', 'trips')
    expect(await screen.findByText('Network data has not been loaded yet.')).toBeTruthy()
    change('Search timetable kind', 'derived')
    change('Search day type', 'saturday')
    change('Search text', 'invalid')
    click('Search')
    expect(await screen.findByText('Invalid query')).toBeTruthy()
    change('Search text', '  line one  ')
    click('Search')
    fireEvent.click(await result(/P1.*Saturday/))
    expect(await screen.findByText('Trip is missing')).toBeTruthy()
    expect(await result(/P1.*Saturday/)).toBeTruthy()
    expect(calls.mock.calls.some(([path]) => path === `${base}/trips?q=line+one&timetable_kind=derived&day_type=saturday`)).toBe(true)
  })

  it('keeps edits after rejection, refreshes the version on conflict and only writes on explicit resubmission', async () => {
    const latest = {...line, name: 'Concurrent value', version: 2}
    let reading = line
    const calls = host((path, options) => {
      if (path === base + '/lines') return page([line])
      if (!isWrite(options)) return reading
      const body = options?.body as {expected_version: number; name: string}
      if (body.name === 'Bad value') throw rejected(422, 'validation_failed', 'Network checks failed', {
        problems: [{failed: 'Line name', why: 'Conflicts with the fixture', how_to_fix: 'Use a distinct value.'}],
      })
      if (body.expected_version === 1) {
        reading = latest
        throw rejected(409, 'version_conflict', 'Record changed', {current: latest})
      }
      return {...latest, name: body.name, version: 3}
    })
    fireEvent.click(await result(/L1.*Line One/))
    await editor().findByLabelText('Name')
    change('Name', 'Bad value')
    click('Save changes')
    expect(await screen.findByText(/Use a distinct value/)).toBeTruthy()
    change('Name', 'My draft')
    click('Save changes')
    await screen.findByText('Record changed')
    click('Check saved state')
    await screen.findByText(/"name": "Concurrent value"/)
    click('Use current version and keep draft')
    expect((editor().getByLabelText('Name') as HTMLInputElement).value).toBe('My draft')
    expect(calls.mock.calls.filter(([, options]) => isWrite(options))).toHaveLength(2)
    click('Save changes')
    expect(await editor().findByText(/version 3/)).toBeTruthy()
    expect(calls.mock.calls.filter(([, options]) => isWrite(options)).at(-1)?.[1]?.body).toMatchObject({
      name: 'My draft', expected_version: 2,
    })
  })

  it('blocks dot-segment IDs and reopens a record with an ordinary dotted ID', async () => {
    const saved = {...line, id: 'linha.1', name: 'Dotted line'}
    const calls = host((path, options) => {
      if (path === base + '/lines/linha.1' || isWrite(options)) return saved
      return page([{id: saved.id, code: saved.code, name: saved.name, origin: 'staff', in_service: true}])
    })
    click('New line')
    change('Name', saved.name)
    change('Code', saved.code)
    change('Color (hex)', saved.color)
    for (const id of ['.', '..']) {
      change('Record ID', id)
      click('Create record')
      expect(await editor().findByText(/The ID cannot be/)).toBeTruthy()
      expect(calls.mock.calls.filter(([, options]) => isWrite(options))).toHaveLength(0)
    }
    change('Record ID', saved.id)
    click('Create record')
    expect(await editor().findByText(/In service.*version 1/)).toBeTruthy()
    expect(calls.mock.calls.filter(([, options]) => isWrite(options))).toEqual([
      [base + '/lines', expect.objectContaining({method: 'POST', body: expect.objectContaining({id: saved.id})})],
    ])
    click('Close active editor')
    fireEvent.click(await result(/Dotted line/))
    expect(await editor().findByText(/In service.*version 1/)).toBeTruthy()
    expect(calls.mock.calls.some(([path]) => path === base + '/lines/linha.1')).toBe(true)
  })

  it('reconciles an ambiguous creation and a duplicate by stable ID without sending another write', async () => {
    let stored: typeof line | undefined
    const calls = host((path, options) => {
      if (isWrite(options)) {
        if (stored) throw rejected(409, 'already_exists', 'ID exists')
        stored = {...line, id: 'L9', name: 'Replacement', code: 'Nine'}
        throw new TypeError('response lost')
      }
      if (path.endsWith('/L9')) return stored
      return page()
    })
    click('New line')
    change('Record ID', 'L9')
    change('Name', 'Replacement')
    change('Code', 'Nine')
    change('Color (hex)', '#347abc')
    click('Create record')
    await screen.findByText('Review write outcome')
    click('Check saved state')
    expect(await screen.findByText('The submitted values are stored.')).toBeTruthy()
    expect(calls.mock.calls.filter(([, options]) => isWrite(options))).toHaveLength(1)
    click('New line')
    change('Record ID', 'L9')
    change('Name', 'Different draft')
    change('Code', 'Alt')
    click('Create record')
    await screen.findByText('ID exists')
    click('Check saved state')
    await screen.findByText(/Current version 1/)
    click('Choose another ID')
    expect((editor().getByLabelText('Record ID') as HTMLInputElement).value).toBe('')
    expect((editor().getByRole('textbox', {name: 'Name'}) as HTMLInputElement).value).toBe('Different draft')
  })

  it('keeps the original editor while a dependency is retired, then checks ambiguous retirement and replacement progress', async () => {
    let latestTrip = trip
    let latestTimetable = timetable
    const calls = host((path) => {
      if (path === `${base}/timetables/T1/retire`) {
        if (latestTrip.in_service) throw rejected(409, 'in_use', 'Still used', {used_by: [{kind: 'trip', id: 'P1'}]})
        latestTimetable = {...timetable, in_service: false, version: 2}
        throw new TypeError('response lost')
      }
      if (path === `${base}/trips/P1/retire`) return (latestTrip = {...trip, in_service: false, version: 3})
      if (path === `${base}/timetables/T1`) return latestTimetable
      if (path === `${base}/trips/P1`) return latestTrip
      return path === `${base}/timetables` ? page([{...schedule, id: 'T1', origin: 'staff', valid_from: timetable.valid_from, in_service: latestTimetable.in_service}]) : page()
    })
    click('Track a replacement')
    change('Record type', 'timetables')
    fireEvent.click(await result(/T1.*derived/))
    await editor().findByLabelText('Valid from')
    click('Retire…')
    click('Confirm retirement')
    fireEvent.click(await editor().findByRole('button', {name: 'Open trip P1'}))
    expect(await editor().findByRole('heading', {name: 'trip P1'})).toBeTruthy()
    click('Retire…')
    click('Confirm retirement')
    await editor().findByText(/Retired.*version 3/)
    fireEvent.click(await editor().findByRole('button', {name: 'T1'}))
    expect(editor().getByText('Still used')).toBeTruthy()
    click('Retire…')
    click('Confirm retirement')
    await editor().findByText('Review write outcome')
    click('Check saved state')
    expect(await editor().findByText(/Retired.*version 2/)).toBeTruthy()
    click('Check replacement steps')
    expect(await within(screen.getByRole('region', {name: 'Replacement steps'})).findAllByText(/Matches stored record/)).toHaveLength(2)
    expect(calls.mock.calls.filter(([path]) => path.endsWith('/retire'))).toHaveLength(3)
  })

  it('preserves a 24+ hour departure, null arrival and immutable trip IDs in the versioned payload', async () => {
    const calls = host((path, options) => {
      if (path === `${base}/trips/P1`) return options?.method === 'PUT'
        ? {...trip, ...(options.body as object), expected_version: undefined, version: 3}
        : trip
      return path === `${base}/trips` ? page([{...schedule, id: 'P1', origin: 'staff', in_service: true, timetable_id: 'T1', variant_id: 'V1'}]) : page()
    })
    change('Record type', 'trips')
    fireEvent.click(await result(/P1.*Saturday/))
    expect((await editor().findByLabelText('Variant ID') as HTMLInputElement).readOnly).toBe(true)
    const fields = within(editor().getByRole('group', {name: 'Position 1'}))
    fireEvent.change(fields.getByLabelText('Departure'), {target: {value: '24:05:00'}})
    click('Save changes')
    await editor().findByText(/version 3/)
    expect(calls.mock.calls.find(([, options]) => options?.method === 'PUT')?.[1]?.body).toEqual({
      timetable_id: 'T1', variant_id: 'V1', expected_version: 2,
      stop_times: [{position: 1, departure_local_time: '24:05:00', arrival_local_time: null}, trip.stop_times[1]],
    })
  })

  it('protects imported stop positions and submits staff geometry in longitude-latitude order', async () => {
    const imported = {
      ...variant, origin: 'snapshot', version: 3,
      stops: [{stop_id: 'A', lat: 40, lon: -8}, {stop_id: 'B', lat: 41, lon: -9}],
      shape: [[-8, 40], [-9, 41]],
    }
    const calls = host((path, options) => {
      if (path === `${base}/variants/V1`) return imported
      if (path === `${base}/variants` && isWrite(options)) return {...(options?.body as object),
        origin: 'staff', in_service: true, version: 1,
      }
      return path === `${base}/variants` ? page([{...variant, ...context}]) : page()
    })
    change('Record type', 'variants')
    fireEvent.click(await result(/V1.*outbound/))
    const snapshot = within(await editor().findByRole('group', {name: 'Position 1'}))
    expect((snapshot.getByLabelText('Stop ID') as HTMLInputElement).readOnly).toBe(true)
    expect((snapshot.getByLabelText('Latitude') as HTMLInputElement).readOnly).toBe(true)
    expect(editor().queryByRole('button', {name: 'Add stop'})).toBeNull()
    click('New variant')
    change('Record ID', 'V2')
    change('Line ID', 'L1')
    for (const [index, stop] of imported.stops.entries()) {
      click('Add stop')
      click('Add shape point')
      const row = within(editor().getByRole('group', {name: `Position ${index + 1}`}))
      fireEvent.change(row.getByLabelText('Stop ID'), {target: {value: stop.stop_id}})
      const point = within(editor().getByRole('group', {name: `Point ${index + 1}`}))
      for (const fields of [row, point]) {
        fireEvent.change(fields.getByLabelText('Latitude'), {target: {value: stop.lat.toString()}})
        fireEvent.change(fields.getByLabelText('Longitude'), {target: {value: stop.lon.toString()}})
      }
    }
    click('Create record')
    await editor().findByRole('heading', {name: 'variant V2'})
    expect(calls.mock.calls.find(([, options]) => options?.method === 'POST')?.[1]?.body).toEqual({
      id: 'V2', line_id: 'L1', direction: 'outbound', stops: imported.stops, shape: imported.shape,
    })
  })

  it('keeps an ambiguous edit locked while reconciliation is unavailable and can verify it later', async () => {
    let store = line
    let readFailures = 0
    const calls = host((path, options) => {
      if (path === base + '/lines') return page([store])
      if (options?.method === 'PUT') {
        store = {...line, name: 'Possibly saved', version: 2}
        readFailures = 1
        throw new TypeError('response lost')
      }
      if (readFailures > 0) {
        readFailures--
        throw rejected(503, 'database_unavailable', 'Down')
      }
      return store
    })
    fireEvent.click(await result(/L1.*Line One/))
    await editor().findByLabelText('Name')
    change('Name', 'Possibly saved')
    click('Save changes')
    await screen.findByText('Review write outcome')
    click('Check saved state')
    await screen.findByText('Network storage is temporarily unavailable.')
    expect(screen.getByRole('button', {name: 'Save changes'}).matches(':disabled')).toBe(true)
    click('Check saved state')
    await screen.findByText('The submitted values are stored.')
    expect(calls.mock.calls.filter(([, options]) => isWrite(options))).toHaveLength(1)
  })

  it.each([401, 403])('clears records and drafts after an HTTP %s, including late data', async (status) => {
    let finish!: (value: unknown) => void
    const late = new Promise((resolve) => { finish = resolve })
    host((path, options) => {
      if (isWrite(options)) throw rejected(status, 'forbidden', 'No access')
      if (path.endsWith('/L1')) return line
      if (path.endsWith('cursor=pending')) return late
      return page([line], 'pending')
    })
    fireEvent.click(await result(/L1.*Line One/))
    await editor().findByLabelText('Name')
    change('Name', 'Private draft')
    click('Load more')
    click('Save changes')
    expect(await screen.findByText('Network access unavailable')).toBeTruthy()
    expect(screen.queryByDisplayValue('Private draft')).toBeNull()
    await act(async () => finish(page([{...line, id: 'late private record'}])))
    expect(screen.queryByText('late private record')).toBeNull()
  })
})
