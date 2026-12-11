import { expect, it } from 'vitest'
import { addDays, lisbonDay, lisbonDayStart } from './lisbon'

it('starts a day at Lisbon midnight in winter, in summer and on both clock changes', () => {
  expect(lisbonDayStart('2026-12-07')).toBe('2026-12-07T00:00:00.000Z')
  expect(lisbonDayStart('2026-07-01')).toBe('2026-06-30T23:00:00.000Z')
  expect(lisbonDayStart('2026-03-29')).toBe('2026-03-29T00:00:00.000Z')
  expect(lisbonDayStart('2026-03-30')).toBe('2026-03-29T23:00:00.000Z')
  expect(lisbonDayStart('2026-10-25')).toBe('2026-10-24T23:00:00.000Z')
  expect(lisbonDayStart('2026-10-26')).toBe('2026-10-26T00:00:00.000Z')
})

it('names the Lisbon day of an instant and adds days across months', () => {
  expect(lisbonDay(new Date('2026-06-30T23:30:00Z'))).toBe('2026-07-01')
  expect(addDays('2026-12-31', 1)).toBe('2027-01-01')
})
