CREATE TABLE creditor_dispatch_jobs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    content_type TEXT NOT NULL CHECK (content_type IN ('application/xml', 'application/json')),
    payload TEXT NOT NULL,
    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    deadline_at TIMESTAMPTZ NOT NULL,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (debtor, end_to_end_id),
    FOREIGN KEY (debtor, end_to_end_id) REFERENCES clearing_payments
);

CREATE INDEX creditor_dispatch_jobs_due ON creditor_dispatch_jobs (next_attempt_at, id);
