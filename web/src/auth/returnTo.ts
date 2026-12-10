// Only retain internal passenger destinations used by authentication links.
export function passengerReturnTo(value: unknown) {
  if (typeof value !== 'string') return '/account'
  return /^\/(?:tickets|wallet(?:\/[A-Za-z0-9._~%!-]+)?|notifications(?:\/subscriptions)?(?:\?filter=all)?)$/.test(value)
    && value !== '/wallet/.' && value !== '/wallet/..' ? value : '/account'
}
