#!/usr/bin/env bash
# Connect the DEI VPN and check SSH to the DEI VMs (macOS).
#   scripts/vm-connect.sh            connect and check both VMs
#   scripts/vm-connect.sh staging    ...then open a shell on staging (or: prod)
#   scripts/vm-connect.sh web        ...then open the staging web app in the browser
# Always leaves a background tunnel serving the staging web app on http://localhost:18082.
# No secrets here: the VPN login lives in the macOS keychain ("DEI-VPN" L2TP service)
# and SSH uses ~/.ssh/metro_vms through the metro-staging / metro-prod aliases in ~/.ssh/config.
set -euo pipefail
VPN=${DEI_VPN_SERVICE:-DEI-VPN}

[[ "$(uname)" == Darwin ]] || { echo "vm-connect: macOS only, skipping"; exit 0; }

status() { scutil --nc status "$VPN" 2>/dev/null | head -1; }
if [[ "$(status)" != Connected ]]; then
  echo "Connecting $VPN..."
  # networksetup reads the keychain like the System Settings toggle; `scutil --nc start`
  # fails with "incorrect user shared secret" for this L2TP service.
  networksetup -connectpppoeservice "$VPN" || { echo "No VPN service named $VPN (System Settings > VPN)" >&2; exit 1; }
  for _ in $(seq 1 20); do [[ "$(status)" == Connected ]] && break; sleep 1; done
fi
[[ "$(status)" == Connected ]] || { echo "VPN did not connect; see /var/log/ppp.log" >&2; exit 1; }
echo "VPN: connected"

ok=0
for host in metro-staging metro-prod; do
  if ssh -o BatchMode=yes -o ConnectTimeout=8 "$host" true 2>/dev/null; then
    echo "$host: ssh ok"
  else
    echo "$host: ssh FAILED (check ~/.ssh/config alias and ~/.ssh/metro_vms)" >&2; ok=1
  fi
done

# Keep the staging web app on http://localhost:$WEB (18082 avoids the local stack's 8082).
WEB=${STAGING_WEB_PORT:-18082}
if curl -s -o /dev/null -m 3 "http://127.0.0.1:$WEB/healthz"; then
  echo "staging web: http://localhost:$WEB (tunnel already up)"
elif ssh -f -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -o ServerAliveCountMax=3 \
    -L "$WEB:127.0.0.1:8082" metro-staging 2>/dev/null; then
  echo "staging web: http://localhost:$WEB"
else
  echo "staging web: tunnel FAILED (is port $WEB free?)" >&2; ok=1
fi

case "${1:-}" in
  staging) exec ssh metro-staging ;;
  prod) exec ssh metro-prod ;;
  web) open "http://localhost:$WEB" ;;
  "") ;;
  *) echo "usage: $0 [staging|prod|web]" >&2; exit 2 ;;
esac
exit "$ok"
