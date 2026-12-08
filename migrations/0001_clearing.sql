CREATE TABLE clearing_positions (
    participant TEXT NOT NULL,
    currency TEXT NOT NULL,
    available NUMERIC NOT NULL CHECK (available >= 0 AND available < 'Infinity'::numeric),
    reserved NUMERIC NOT NULL DEFAULT 0 CHECK (reserved >= 0 AND reserved < 'Infinity'::numeric),
    PRIMARY KEY (participant, currency)
);

CREATE TABLE clearing_payments (
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    creditor TEXT NOT NULL,
    currency TEXT NOT NULL,
    amount NUMERIC NOT NULL CHECK (amount > 0 AND amount < 'Infinity'::numeric),
    state TEXT NOT NULL CHECK (state IN ('pending', 'reserved', 'settled', 'rejected')),
    rejection TEXT,
    PRIMARY KEY (debtor, end_to_end_id),
    UNIQUE (debtor, end_to_end_id, currency),
    CHECK (debtor <> creditor),
    CHECK ((state = 'rejected') = (rejection IS NOT NULL)),
    CHECK (rejection IN ('creditor', 'timeout', 'liquidity')),
    FOREIGN KEY (debtor, currency) REFERENCES clearing_positions DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (creditor, currency) REFERENCES clearing_positions DEFERRABLE INITIALLY DEFERRED
);

-- Each journal row stores both sides of one movement, with a shared amount.
CREATE TABLE clearing_journal (
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    currency TEXT NOT NULL,
    phase TEXT NOT NULL CHECK (phase IN ('reservation', 'finalization')),
    from_participant TEXT NOT NULL,
    from_bucket TEXT NOT NULL CHECK (from_bucket IN ('available', 'reserved')),
    to_participant TEXT NOT NULL,
    to_bucket TEXT NOT NULL CHECK (to_bucket IN ('available', 'reserved')),
    amount NUMERIC NOT NULL CHECK (amount > 0 AND amount < 'Infinity'::numeric),
    posted_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (debtor, end_to_end_id, phase),
    FOREIGN KEY (debtor, end_to_end_id, currency)
        REFERENCES clearing_payments (debtor, end_to_end_id, currency),
    FOREIGN KEY (from_participant, currency) REFERENCES clearing_positions,
    FOREIGN KEY (to_participant, currency) REFERENCES clearing_positions,
    CHECK ((from_participant, from_bucket) <> (to_participant, to_bucket))
);

CREATE VIEW clearing_postings AS
SELECT debtor, end_to_end_id, currency, phase, from_participant AS participant,
       from_bucket AS bucket, -amount AS delta, posted_at
FROM clearing_journal
UNION ALL
SELECT debtor, end_to_end_id, currency, phase, to_participant, to_bucket, amount, posted_at
FROM clearing_journal;
