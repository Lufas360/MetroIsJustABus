import type { Ref } from './api'
import { type Draft, type Kind, type Coordinates, type Values, dayTypes, dayLabels, timetableKinds } from './api'

export function blankDraft(kind: Kind): Draft {
  switch (kind) {
    case 'lines': return {kind, values: {code: '', name: '', color: '#172b4d'}}
    case 'stops': return {kind, values: {name: '', lat: NaN, lon: NaN}}
    case 'variants': return {kind, values: {line_id: '', direction: 'outbound', stops: [], shape: []}}
    case 'timetables': return {kind, values: {line_id: '', day_type: 'working_day', kind: 'official', valid_from: ''}}
    case 'trips': return {kind, values: {timetable_id: '', variant_id: '', stop_times: []}}
  }
}

function CoordinateFields({values, onChange, readOnly}: {values: Coordinates; onChange: (values: Coordinates) => void; readOnly?: boolean}) {
  return <div className="network-fields">
    {(['lat', 'lon'] as const).map((field) => <label key={field}>
      {field === 'lat' ? 'Latitude' : 'Longitude'}
      <input type="number" step="any" min={field === 'lat' ? -90 : -180} max={field === 'lat' ? 90 : 180}
        required readOnly={readOnly} value={Number.isNaN(values[field]) ? '' : values[field]}
        onChange={(event) => onChange({...values, [field]: event.currentTarget.valueAsNumber})} />
    </label>)}
  </div>
}

function removeAt<T>(items: T[], index: number) {
  return items.filter((_, position) => position !== index)
}

function replaceAt<T>(items: T[], index: number, item: T) {
  return items.map((old, position) => position === index ? item : old)
}

function ScheduleFields({draft, onChange, editing, open}: Pick<Props, 'onChange' | 'open'> & {
  draft: Extract<Draft, {kind: 'timetables' | 'trips'}>
  editing: boolean
}) {
  if (draft.kind === 'timetables') {
    const values = draft.values
    const update = (patch: Partial<Values['timetables']>) => onChange({kind: 'timetables', values: {...values, ...patch}})
    return <><div className="network-fields">
      <label>Line ID<input required value={values.line_id} onChange={(event) => update({line_id: event.target.value})} /></label>
      <label>Timetable kind<select value={values.kind} onChange={(event) => update({kind: event.target.value as Values['timetables']['kind']})}>
        {timetableKinds.map((kind) => <option key={kind} value={kind}>{kind === 'official' ? 'Official' : 'Derived'}</option>)}
      </select></label>
      <label>Day type<select value={values.day_type} onChange={(event) => update({day_type: event.target.value as Values['timetables']['day_type']})}>
        {dayTypes.map((day) => <option key={day} value={day}>{dayLabels[day]}</option>)}
      </select></label>
      <label>Valid from<input required type="date" value={values.valid_from} onChange={(event) => update({valid_from: event.target.value})} /></label>
    </div>
      {values.line_id && <button type="button" onClick={() => open({kind: 'lines', id: values.line_id})}>Open line {values.line_id}</button>}
      {editing && <p className="network-note">A timetable with trips keeps its line, timetable kind and day type.</p>}
    </>
  }

  const values = draft.values
  const update = (patch: Partial<Values['trips']>) => onChange({kind: 'trips', values: {...values, ...patch}})
  const timePattern = '[0-9]{2}:[0-5][0-9]:[0-5][0-9]'
  return <>
    <div className="network-fields">
      <label>Timetable ID<input required readOnly={editing} value={values.timetable_id} onChange={(event) => update({timetable_id: event.target.value})} /></label>
      <label>Variant ID<input required readOnly={editing} value={values.variant_id} onChange={(event) => update({variant_id: event.target.value})} /></label>
    </div>
    <div className="network-actions">
      {values.timetable_id && <button type="button" onClick={() => open({kind: 'timetables', id: values.timetable_id})}>Open timetable {values.timetable_id}</button>}
      {values.variant_id && <button type="button" onClick={() => open({kind: 'variants', id: values.variant_id})}>Open variant {values.variant_id}</button>}
    </div>
    <h4>Stop times</h4>
    <p className="network-note">Enter elapsed service-day times as HH:MM:SS, through 36:00:00. Leave arrival blank when it is unknown.</p>
    {values.stop_times.map((time, index) => <fieldset className="network-row" key={time.position}>
      <legend>Position {time.position}</legend>
      <div className="network-fields">
        <label>Departure<input required pattern={timePattern} placeholder="24:05:00" value={time.departure_local_time}
          onChange={(event) => update({stop_times: replaceAt(values.stop_times, index, {...time, departure_local_time: event.target.value})})} /></label>
        <label>Arrival<input pattern={timePattern} placeholder="Unknown" value={time.arrival_local_time ?? ''}
          onChange={(event) => update({stop_times: replaceAt(values.stop_times, index, {...time, arrival_local_time: event.target.value || null})})} /></label>
      </div>
    </fieldset>)}
    <div className="network-actions">
      <button type="button" onClick={() => update({stop_times: [...values.stop_times, {
        position: values.stop_times.length + 1, departure_local_time: '', arrival_local_time: null,
      }]})}>Add stop time</button>
      {values.stop_times.length > 0 && <button type="button" onClick={() => update({stop_times: values.stop_times.slice(0, -1)})}>Remove last stop time</button>}
    </div>
  </>
}

type Props = {
  draft: Draft
  onChange: (draft: Draft) => void
  editing: boolean
  snapshot: boolean
  open: (ref: Ref) => void
}

export function NetworkForm({draft, onChange, editing, snapshot, open}: Props) {
  switch (draft.kind) {
    case 'lines': {
      const values = draft.values
      return <div className="network-fields">
        <label>Code<input required value={values.code} onChange={(event) => onChange({...draft, values: {...values, code: event.target.value}})} /></label>
        <label>Name<input required value={values.name} onChange={(event) => onChange({...draft, values: {...values, name: event.target.value}})} /></label>
        <label>Color (hex)<input required pattern="#[a-fA-F0-9]{6}" value={values.color}
          onChange={(event) => onChange({...draft, values: {...values, color: event.target.value}})} /></label>
      </div>
    }
    case 'stops': {
      const values = draft.values
      return <>
        <label>Name<input required value={values.name} onChange={(event) => onChange({...draft, values: {...values, name: event.target.value}})} /></label>
        <CoordinateFields values={values} onChange={(coords) => onChange({...draft, values: {...values, ...coords}})} />
      </>
    }
    case 'variants': {
      const values = draft.values
      const update = (patch: Partial<Values['variants']>) => onChange({kind: 'variants', values: {...values, ...patch}})
      return <>
        <div className="network-fields">
          <label>Line ID<input required value={values.line_id} onChange={(event) => update({line_id: event.target.value})} /></label>
          <label>Direction<select value={values.direction} onChange={(event) => update({direction: event.target.value as Values['variants']['direction']})}>
            <option value="outbound">Outbound</option><option value="inbound">Inbound</option>
          </select></label>
        </div>
        {values.line_id && <button type="button" onClick={() => open({kind: 'lines', id: values.line_id})}>Open line {values.line_id}</button>}
        <h4>Stops in travel order</h4>
        {snapshot && <p className="network-note">Snapshot variants keep their imported stops and positions. Create a staff variant to change them.</p>}
        {values.stops.map((stop, index) => <fieldset className="network-row" key={index}>
          <legend>Position {index + 1}</legend>
          <label>Stop ID<input required readOnly={snapshot} value={stop.stop_id}
            onChange={(event) => update({stops: replaceAt(values.stops, index, {...stop, stop_id: event.target.value})})} /></label>
          <CoordinateFields values={stop} readOnly={snapshot} onChange={(coords) => update({stops: replaceAt(values.stops, index, {...stop, ...coords})})} />
          <div className="network-actions">
            {stop.stop_id && <button type="button" onClick={() => open({kind: 'stops', id: stop.stop_id})}>Open stop {stop.stop_id}</button>}
            {!snapshot && <button type="button" onClick={() => update({stops: removeAt(values.stops, index)})}>Remove stop {index + 1}</button>}
          </div>
        </fieldset>)}
        {!snapshot && <button type="button" onClick={() => update({stops: [...values.stops, {stop_id: '', lat: NaN, lon: NaN}]})}>Add stop</button>}
        <h4>Shape points</h4>
        {values.shape.map(([lon, lat], index) => <fieldset className="network-row" key={index}>
          <legend>Point {index + 1}</legend>
          <CoordinateFields values={{lat, lon}} onChange={(coords) => update({shape: replaceAt(values.shape, index, [coords.lon, coords.lat])})} />
          <button type="button" onClick={() => update({shape: removeAt(values.shape, index)})}>Remove point {index + 1}</button>
        </fieldset>)}
        <button type="button" onClick={() => update({shape: [...values.shape, [NaN, NaN]]})}>Add shape point</button>
      </>
    }
    case 'timetables':
    case 'trips':
      return <ScheduleFields draft={draft} onChange={onChange} open={open} editing={editing} />
  }
}
