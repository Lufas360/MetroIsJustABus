-- Audit entries about ticket types and voided tickets (feature 010f, FR-38, FR-41).
-- tickets.voided_at exists since 0011; this feature is the one that writes it.
ALTER TABLE audit_log DROP CONSTRAINT audit_log_subject_kind_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_subject_kind_check
    CHECK (subject_kind IN ('account', 'device', 'device_key', 'disruption',
                            'line', 'stop', 'variant', 'timetable', 'trip',
                            'ticket_type', 'ticket'));
