"""FR-12/16: real local simulator controls, restart and pending-delivery recovery.

Run with the same COMPOSE_FILE, project, IMAGE_TAG and ports as the stack. --outages stops/restarts only
that project's gateway/simulator and exercises a >30-second offline fault when a
scheduled bus is active. No clock acceleration or fabricated production trips.
"""
import argparse
import json
import os
import subprocess
import time
import uuid

from auth_e2e import call

SIM = f"http://127.0.0.1:{os.environ.get('SIMULATOR_PORT', '8084')}"
CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
HEADERS = {'X-Service-Token': os.environ.get('AUTH_SERVICE_TOKEN', 'dev-only-service-token')}


def eventually(label, check, seconds=60):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if check():
                print('ok   ', label)
                return
        except (OSError, AssertionError):
            pass
        time.sleep(.5)
    raise AssertionError(f'timed out: {label}')


def fleet():
    status, body = call('GET', SIM + '/api/v1/vehicles', HEADERS)
    assert status == 200, status
    return body


def control(vehicle, body, key=None):
    return call('POST', SIM + f'/api/v1/vehicles/{vehicle}/faults',
                {**HEADERS, 'Idempotency-Key': str(key or uuid.uuid4())}, body)


def compose(*args):
    subprocess.run(['docker', 'compose', *args], check=True, capture_output=True, timeout=90)


def validate_compose_service(service, image, port, records):
    assert len(records) == 1, f'{service}: use an isolated one-instance test project'
    record = records[0]
    assert record.get('Image') == image, f'{service}: running image differs from Compose; set the tested IMAGE_TAG/COMPOSE_FILE'
    assert any(int(p.get('PublishedPort', 0)) == port for p in record.get('Publishers') or []), f'{service}: published port differs from the test API target'


def check_compose_context():
    config = json.loads(subprocess.run(['docker', 'compose', 'config', '--format', 'json'], check=True, capture_output=True, text=True).stdout)
    for service, variable, default in [('telemetry-gateway', 'GATEWAY_PORT', '8083'), ('bus-simulator', 'SIMULATOR_PORT', '8084')]:
        raw = subprocess.run(['docker', 'compose', 'ps', '--format', 'json', service], check=True, capture_output=True, text=True).stdout.strip()
        try:
            parsed = json.loads(raw)
            records = [parsed] if isinstance(parsed, dict) else parsed
        except json.JSONDecodeError:
            records = [json.loads(line) for line in raw.splitlines() if line.strip()]
        validate_compose_service(service, config['services'][service]['image'], int(os.environ.get(variable, default)), records)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--outages', action='store_true')
    args = parser.parse_args()
    if args.outages:
        check_compose_context()
    eventually('simulator ready with real schedule data', lambda: call('GET', SIM + '/readyz')[0] == 200)
    assert call('GET', SIM + '/api/v1/vehicles')[0] == 401
    values = fleet()
    assert values and [v['vehicle_id'] for v in values] == sorted(v['vehicle_id'] for v in values)
    assert all('key' not in v for v in values)
    vehicle = values[0]['vehicle_id']
    key = uuid.uuid4()
    body = {'kind': 'offline', 'duration_seconds': 40}
    first = control(vehicle, body, key)
    assert first[0] == 200, first
    assert control(vehicle, body, key) == first
    assert control(vehicle, {'kind': 'reset'}, key)[0] == 409
    assert control(vehicle, {'kind': 'delay', 'duration_seconds': 10})[0] == 409
    assert next(v for v in fleet() if v['vehicle_id'] == vehicle)['state'] == 'offline'
    assert control(vehicle, {'kind': 'reset'})[0] == 200
    assert control(vehicle, {'kind': 'delay', 'duration_seconds': 1})[0] == 200
    assert control(vehicle, {'kind': 'reset'})[0] == 200
    before = next(v for v in fleet() if v['vehicle_id'] == vehicle)['last_sequence']
    assert control(vehicle, {'kind': 'breakdown', 'duration_seconds': 1})[0] == 200
    assert control(vehicle, {'kind': 'reset'})[0] == 200
    eventually('status messages reach the real gateway', lambda: next(v for v in fleet() if v['vehicle_id'] == vehicle)['last_send_ok'])
    assert control(vehicle, {'kind': 'duplicate'})[0] == 200
    eventually('duplicate replay drains', lambda: next(v for v in fleet() if v['vehicle_id'] == vehicle)['pending_count'] == 0)
    assert next(v for v in fleet() if v['vehicle_id'] == vehicle)['last_sequence'] > before
    print('ok    fault replay, conflict, delay, breakdown, reset and duplicate')

    if args.outages:
        compose('stop', 'telemetry-gateway')
        try:
            assert control(vehicle, {'kind': 'breakdown', 'duration_seconds': 300})[0] == 200
            eventually('operational message queued during gateway outage', lambda: next(v for v in fleet() if v['vehicle_id'] == vehicle)['pending_count'] > 0)
            saved = next(v for v in fleet() if v['vehicle_id'] == vehicle)['last_sequence']
            compose('restart', 'bus-simulator')
            eventually('simulator recovers with the same database', lambda: call('GET', SIM + '/readyz')[0] == 200)
            restored = next(v for v in fleet() if v['vehicle_id'] == vehicle)
            assert restored['last_sequence'] >= saved and restored['pending_count'] > 0
            assert restored['state'] == 'breakdown'
        finally:
            compose('up', '-d', '--no-build', '--wait', 'telemetry-gateway')
        assert control(vehicle, {'kind': 'reset'})[0] == 200
        eventually('original pending events drain after recovery', lambda: next(v for v in fleet() if v['vehicle_id'] == vehicle)['pending_count'] == 0)
        active = [v for v in fleet() if v['state'] == 'running']
        if active:
            vehicle = active[0]['vehicle_id']
            assert control(vehicle, {'kind': 'offline', 'duration_seconds': 50})[0] == 200
            try:
                # Allow a previously in-flight request, then cross FR-13's stale boundary.
                time.sleep(36)
                status, buses = call('GET', CORE + '/api/v1/vehicles')
                assert status == 200 and any(v['vehicle_id'] == vehicle and v['stale'] for v in buses)
                print('ok    >30-second offline period becomes position unknown')
            finally:
                assert control(vehicle, {'kind': 'reset'})[0] == 200
        else:
            print('not exercised: live-position stale boundary (no currently scheduled trip); injected-clock Rust tests cover it')
        for kind in ('delay', 'offline'):
            response = control(vehicle, {'kind': kind, 'duration_seconds': 300})
            assert response[0] == 200
            compose('restart', 'bus-simulator')
            eventually(f'{kind} fault survives process restart', lambda: call('GET', SIM + '/readyz')[0] == 200)
            restored = next(v for v in fleet() if v['vehicle_id'] == vehicle)
            assert restored['fault']['id'] == response[1]['fault_id']
            assert restored['fault']['kind'] == kind
            assert control(vehicle, {'kind': 'reset'})[0] == 200
        duplicate_key = uuid.uuid4()
        duplicate = control(vehicle, {'kind': 'duplicate'}, duplicate_key)
        reset_key = uuid.uuid4()
        reset = control(vehicle, {'kind': 'reset'}, reset_key)
        assert duplicate[0] == reset[0] == 200
        compose('restart', 'bus-simulator')
        eventually('control idempotency ledger survives restart', lambda: call('GET', SIM + '/readyz')[0] == 200)
        assert control(vehicle, {'kind': 'duplicate'}, duplicate_key) == duplicate
        assert control(vehicle, {'kind': 'reset'}, reset_key) == reset
    print('Simulator E2E checks passed')


if __name__ == '__main__':
    main()
