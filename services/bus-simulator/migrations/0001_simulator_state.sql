-- Simulator owns these tables; no core-api table or credential is stored (FR-12/16).
CREATE TABLE simulator_vehicles (
    vehicle_id text PRIMARY KEY,
    state jsonb NOT NULL DEFAULT '{"sequence":0,"journey":null,"next_stop":0,"onboard":0,"delay_ms":0,"fault":null,"last_ack":null,"last_send_ok":false,"lat":null,"lon":null,"recorded_at":null}',
    last_tick timestamptz
);
CREATE TABLE simulator_assignments (
    trip_id text PRIMARY KEY,
    vehicle_id text NOT NULL REFERENCES simulator_vehicles(vehicle_id)
);
CREATE TABLE simulator_pending (
    vehicle_id text NOT NULL REFERENCES simulator_vehicles(vehicle_id),
    sequence bigint NOT NULL CHECK (sequence > 0),
    position boolean NOT NULL,
    message jsonb NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    next_attempt timestamptz NOT NULL DEFAULT now(),
    claimed_until timestamptz,
    PRIMARY KEY (vehicle_id, sequence)
);
CREATE TABLE simulator_fault_requests (
    id uuid PRIMARY KEY,
    vehicle_id text NOT NULL REFERENCES simulator_vehicles(vehicle_id),
    request jsonb NOT NULL,
    response jsonb NOT NULL
);
