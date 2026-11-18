export interface ScheduleSelection { lineId: string; variantId: string; stopId: string }
export interface ScheduleLink { label: string; href: string }

export function scheduleHref({ lineId, variantId, stopId }: ScheduleSelection) {
  return `/network?${new URLSearchParams({ line: lineId, variant: variantId, stop: stopId })}`
}
