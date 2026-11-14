CREATE TABLE payment_requests (
    idempotency_key uuid PRIMARY KEY,
    amount_cents bigint NOT NULL CHECK (amount_cents > 0),
    currency text NOT NULL CHECK (currency = 'EUR'),
    card_number text NOT NULL CHECK (
        card_number IN (
            '4242424242424242',
            '4000000000000002',
            '4000000000000119',
            '4000000000003063',
            '4000000000009995'
        )
    ),
    description text NOT NULL,
    state text NOT NULL CHECK (state IN ('timeout_reserved', 'completed')),
    charge_id uuid UNIQUE,
    result_status text CHECK (result_status IN ('approved', 'declined')),
    decline_reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (
            state = 'timeout_reserved'
            AND card_number = '4000000000000119'
            AND charge_id IS NULL
            AND result_status IS NULL
            AND decline_reason IS NULL
        )
        OR
        (
            state = 'completed'
            AND card_number <> '4000000000000119'
            AND charge_id IS NOT NULL
            AND result_status IS NOT NULL
            AND (
                (
                    card_number = '4000000000000002'
                    AND result_status = 'declined'
                    AND decline_reason IS NOT NULL
                    AND decline_reason = 'card_declined'
                )
                OR
                (
                    card_number <> '4000000000000002'
                    AND result_status = 'approved'
                    AND decline_reason IS NULL
                )
            )
        )
    )
);
