CREATE TABLE participants (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('bank', 'non_bank')),
    settlement_mode TEXT NOT NULL CHECK (settlement_mode IN ('direct', 'sponsored')),
    sponsor_id TEXT REFERENCES participants(id),
    status TEXT NOT NULL CHECK (status IN ('active', 'suspended')),
    endpoint_url TEXT,
    supported_currencies TEXT[] NOT NULL DEFAULT '{}',
    max_tx_amount NUMERIC CHECK (max_tx_amount IS NULL OR (max_tx_amount > 0 AND max_tx_amount < 'Infinity'::numeric)),
    xmldsig_public_key TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK (
        (settlement_mode = 'direct' AND sponsor_id IS NULL)
        OR (settlement_mode = 'sponsored' AND sponsor_id IS NOT NULL AND sponsor_id <> id)
    )
);

ALTER TABLE clearing_payments
    ADD COLUMN settlement_debtor TEXT,
    ADD COLUMN settlement_creditor TEXT;

UPDATE clearing_payments
SET settlement_debtor = debtor,
    settlement_creditor = creditor;

ALTER TABLE clearing_payments
    ALTER COLUMN settlement_debtor SET NOT NULL,
    ALTER COLUMN settlement_creditor SET NOT NULL,
    DROP CONSTRAINT clearing_payments_debtor_currency_fkey,
    DROP CONSTRAINT clearing_payments_creditor_currency_fkey,
    ADD CONSTRAINT clearing_payments_settlement_debtor_currency_fkey
        FOREIGN KEY (settlement_debtor, currency) REFERENCES clearing_positions DEFERRABLE INITIALLY DEFERRED,
    ADD CONSTRAINT clearing_payments_settlement_creditor_currency_fkey
        FOREIGN KEY (settlement_creditor, currency) REFERENCES clearing_positions DEFERRABLE INITIALLY DEFERRED;

ALTER TABLE clearing_journal
    DROP CONSTRAINT clearing_journal_check,
    ADD CONSTRAINT clearing_journal_check
        CHECK ((from_participant, from_bucket) <> (to_participant, to_bucket) OR phase = 'return');

ALTER TABLE creditor_dispatch_jobs
    ADD COLUMN endpoint_url TEXT,
    ALTER COLUMN port DROP NOT NULL,
    ADD CONSTRAINT creditor_dispatch_jobs_target_check
        CHECK (endpoint_url IS NOT NULL OR port IS NOT NULL);
