CREATE TABLE payment_recalls (
    case_id TEXT PRIMARY KEY,
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'accepted', 'rejected')),
    reason_code TEXT,
    resolution_code TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    resolved_at TIMESTAMPTZ,
    FOREIGN KEY (debtor, end_to_end_id)
        REFERENCES clearing_payments (debtor, end_to_end_id)
);

CREATE INDEX idx_payment_recalls_payment ON payment_recalls (debtor, end_to_end_id);
