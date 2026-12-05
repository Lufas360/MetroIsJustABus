export interface ScheduleSelection { lineId: string; variantId: string; stopId: string; date?: string }
export interface ScheduleLink { label: string; href: string }

export function scheduleHref({ lineId, variantId, stopId, date }: ScheduleSelection) {
  const params = new URLSearchParams({ line: lineId, variant: variantId, stop: stopId })
  if (date) params.set('date', date)
  return `/network?${params}`
}
