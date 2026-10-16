-- Starting schema: network (FR-01) and the transactional outbox (NFR-09).
-- Stream owners extend this with new migrations; never edit an applied migration.

CREATE TABLE lines (
    id    TEXT PRIMARY KEY,
    code  TEXT NOT NULL UNIQUE,
    name  TEXT NOT NULL,
    color TEXT NOT NULL
);

CREATE TABLE stops (
    id   TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    lat  DOUBLE PRECISION NOT NULL,
    lon  DOUBLE PRECISION NOT NULL
);

CREATE TABLE line_stops (
    line_id  TEXT NOT NULL REFERENCES lines (id),
    position INTEGER NOT NULL,
    stop_id  TEXT NOT NULL REFERENCES stops (id),
    PRIMARY KEY (line_id, position)
);

-- Route geometry as GeoJSON LineString coordinates [[lon, lat], ...] (FR-01.2).
CREATE TABLE line_shapes (
    line_id     TEXT PRIMARY KEY REFERENCES lines (id),
    coordinates JSONB NOT NULL
);

CREATE TABLE outbox (
    id           UUID PRIMARY KEY,
    subject      TEXT NOT NULL,
    payload      JSONB NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    published_at TIMESTAMPTZ
);

CREATE INDEX outbox_unpublished ON outbox (created_at) WHERE published_at IS NULL;
