-- Accounts, devices and device keys (feature 002; AUTH-005, 011, 012).
-- Seeds are runtime code, never a migration. See specs/002-auth-roles-devices/data-model.md.

CREATE TABLE accounts (
    id uuid PRIMARY KEY,
    email text NOT NULL,
    email_key text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    role text NOT NULL CHECK (role IN ('passenger', 'operator', 'admin')),
    disabled_at timestamptz NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NULL REFERENCES accounts (id),
    password_changed_at timestamptz NOT NULL DEFAULT now()
);

-- Supports the "active administrators" count taken under the advisory lock (AUTH-021).
CREATE INDEX accounts_active_admins_idx ON accounts (id)
    WHERE role = 'admin' AND disabled_at IS NULL;

CREATE TABLE devices (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{1,62}$'),
    device_type text NOT NULL CHECK (device_type IN ('bus', 'validator')),
    name text NOT NULL,
    disabled_at timestamptz NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NULL REFERENCES accounts (id)
);

CREATE TABLE device_keys (
    id uuid PRIMARY KEY,
    device_id text NOT NULL REFERENCES devices (id),
    key_hash bytea NOT NULL UNIQUE,
    key_hint text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NULL REFERENCES accounts (id),
    revoked_at timestamptz NULL,
    revoked_by uuid NULL REFERENCES accounts (id)
);

CREATE INDEX device_keys_device_id_idx ON device_keys (device_id);
