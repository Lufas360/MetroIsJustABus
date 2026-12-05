const serviceDay = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Europe/Lisbon', year: 'numeric', month: '2-digit', day: '2-digit',
})

export function lisbonServiceDate(instant: Date | number = Date.now()) {
  return serviceDay.format(instant)
}
