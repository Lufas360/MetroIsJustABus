import { destinationTime } from '../api/stopTimes'
import type { LineSummary, ScheduledTrip, StopSummary, TripsAnswer } from '../api/types'

export interface DirectJourney {
  line: LineSummary
  trip: ScheduledTrip
  origin: ScheduledTrip['stop_times'][number]
  destination: ScheduledTrip['stop_times'][number]
  durationSeconds: number
}

export function sharedLines(lines: LineSummary[], origin: StopSummary, destination: StopSummary) {
  return lines.filter((line) => origin.lines.includes(line.id) && destination.lines.includes(line.id))
}

// Pair stop times within one dated trip, never between different trips or directions.
export function directJourneys(answers: { line: LineSummary; answer: TripsAnswer }[], originId: string, destinationId: string) {
  const result: DirectJourney[] = []
  if (originId === destinationId) return result
  for (const { line, answer } of answers) {
    if (answer.availability !== 'service') continue
    for (const trip of answer.trips) {
      if (trip.line_id !== line.id) continue
      const stops = [...trip.stop_times].sort((a, b) => a.position - b.position)
      for (const origin of stops.filter((stop) => stop.stop_id === originId)) {
        const destination = stops.find((stop) => stop.stop_id === destinationId && stop.position > origin.position)
        if (!destination) continue
        const durationSeconds = (Date.parse(destinationTime(destination)) - Date.parse(origin.expected_at)) / 1000
        if (!Number.isFinite(durationSeconds) || durationSeconds < 0) continue
        result.push({ line, trip, origin, destination, durationSeconds })
      }
    }
  }
  return result.sort((a, b) => Date.parse(a.origin.expected_at) - Date.parse(b.origin.expected_at)
    || Date.parse(destinationTime(a.destination)) - Date.parse(destinationTime(b.destination))
    || a.line.code.localeCompare(b.line.code))
}

export function matchingStops(stops: StopSummary[], text: string) {
  const normalize = (value: string) => value.trim().normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLocaleLowerCase('pt-PT')
  return stops.filter((stop) => normalize(stop.name) === normalize(text))
}

export function findStop(stops: StopSummary[], text: string) {
  const matches = matchingStops(stops, text)
  return matches.length === 1 ? matches[0] : undefined
}
