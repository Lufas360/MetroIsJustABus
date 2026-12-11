import { useEffect, useRef, useState, type FormEvent } from 'react'
import {
  accessLost, applied, failure, intentRef, kinds, labels, readDetail, singular,
  type AdminRequest, type Intent, type Kind, type Ref,
} from './api'

type Action = Intent['action']
export type Step = {ref: Ref; action: Action; intent?: Intent; status: string}

function key({ref, action}: Step) {
  return `${action}:${ref.kind}:${ref.id}`
}

export function recordStep(previous: Step[], intent: Intent, state: 'submitted' | 'recorded' | 'refused') {
  const status = {submitted: 'Check saved state', recorded: 'Recorded', refused: 'Refused'}[state]
  const step = {ref: intentRef(intent), action: intent.action, intent, status}
  return previous.some((item) => key(item) === key(step))
    ? previous.map((item) => key(item) === key(step) ? step : item)
    : [...previous, step]
}

export function ReplacementSteps({request, steps, setSteps, open, onAccessLost}: {
  request: AdminRequest
  steps: Step[]
  setSteps: React.Dispatch<React.SetStateAction<Step[]>>
  open: (ref: Ref) => void
  onAccessLost: () => void
}) {
  const [kind, setKind] = useState<Kind>('variants')
  const [id, setId] = useState('')
  const [action, setAction] = useState<Action>('create')
  const [checking, setChecking] = useState(false)
  const operation = useRef<AbortController | null>(null)

  useEffect(() => () => operation.current?.abort(), [])

  function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!/^[a-zA-Z0-9.-]{1,64}$/.test(id)) return
    const step: Step = {ref: {kind, id}, action, status: 'Planned'}
    setSteps((current) => current.some((item) => key(item) === key(step)) ? current : [...current, step])
    setId('')
  }

  async function check() {
    if (operation.current) return
    const controller = new AbortController()
    operation.current = controller
    setChecking(true)
    for (const step of steps) {
      let status: string
      try {
        const live = await readDetail(request, step.ref, controller.signal)
        if (controller.signal.aborted) return
        if (step.intent) status = applied(step.intent, live) ? 'Matches stored record' : 'Stored state differs'
        else if (step.action === 'retire') status = live.in_service ? 'Still in service' : 'Retired'
        else status = live.in_service ? 'Record exists. Review values.' : 'Record is retired'
      } catch (cause) {
        if (controller.signal.aborted) return
        const err = failure(cause)
        if (accessLost(err)) {
          onAccessLost()
          return
        }
        status = err.status === 404 ? 'Record missing' : err.message
      }
      // A newer mutation result can arrive while a verification read is in flight.
      setSteps((latest) => latest.map((item) => item === step ? {...item, status} : item))
    }
    operation.current = null
    setChecking(false)
  }

  return <section className="network-panel network-replacement" aria-label="Replacement steps">
    <h2>Replacement steps</h2>
    <p>Plan each record change, carry it out in the editor, then check the stored state before continuing.</p>
    <form className="network-fields" onSubmit={add}>
      <label>Step<select value={action} onChange={(e) => setAction(e.target.value as Action)}>
        <option value="create">Create</option><option value="edit">Edit</option><option value="retire">Retire</option>
      </select></label>
      <label>Step record type<select value={kind} onChange={(e) => setKind(e.target.value as Kind)}>
        {kinds.map((kind) => <option key={kind} value={kind}>{labels[kind]}</option>)}
      </select></label>
      <label>Step record ID<input value={id} required pattern="[a-zA-Z0-9.\-]{1,64}" onChange={(e) => setId(e.target.value)} /></label>
      <button type="submit">Add step</button>
    </form>
    {steps.length > 0 && <>
      <ol aria-live="polite">
        {steps.map((step) => <li key={key(step)}>
          {step.action} {singular[step.ref.kind]} <button type="button" onClick={() => open(step.ref)}>{step.ref.id}</button> · {step.status}
        </li>)}
      </ol>
      <button type="button" disabled={checking} onClick={() => void check()}>{checking ? 'Checking steps…' : 'Check replacement steps'}</button>
    </>}
  </section>
}
