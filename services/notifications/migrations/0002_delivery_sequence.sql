CREATE TABLE notification_counters (
    account_id UUID PRIMARY KEY,
    last_sequence BIGINT NOT NULL DEFAULT 0 CHECK (last_sequence >= 0)
);

ALTER TABLE notifications ADD COLUMN delivery_sequence BIGINT;

WITH ranked AS (
    SELECT id, row_number() OVER (
        PARTITION BY account_id ORDER BY created_at ASC, id ASC
    ) AS delivery_sequence
    FROM notifications
)
UPDATE notifications AS notification
SET delivery_sequence = ranked.delivery_sequence
FROM ranked
WHERE notification.id = ranked.id;

ALTER TABLE notifications ALTER COLUMN delivery_sequence SET NOT NULL;
ALTER TABLE notifications ADD CONSTRAINT notifications_delivery_sequence_positive
    CHECK (delivery_sequence > 0);
CREATE UNIQUE INDEX notifications_account_delivery_sequence_idx
    ON notifications (account_id, delivery_sequence);

INSERT INTO notification_counters (account_id, last_sequence)
SELECT account_id, max(delivery_sequence)
FROM notifications
GROUP BY account_id;