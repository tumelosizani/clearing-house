CREATE TABLE dns_batches (
    batch_id TEXT PRIMARY KEY,
    currency TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'settled')),
    closed_at TIMESTAMPTZ
);

CREATE TABLE dns_batch_entries (
    batch_id TEXT NOT NULL REFERENCES dns_batches (batch_id),
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    creditor TEXT NOT NULL,
    amount NUMERIC NOT NULL CHECK (amount > 0 AND amount < 'Infinity'::numeric),
    PRIMARY KEY (batch_id, debtor, end_to_end_id),
    CHECK (debtor <> creditor)
);

CREATE TABLE dns_batch_statements (
    batch_id TEXT NOT NULL REFERENCES dns_batches (batch_id),
    participant TEXT NOT NULL,
    currency TEXT NOT NULL,
    opening_available NUMERIC NOT NULL,
    closing_available NUMERIC NOT NULL,
    net_delta NUMERIC NOT NULL,
    PRIMARY KEY (batch_id, participant)
);
