ALTER TABLE dns_batch_entries
    ADD COLUMN settlement_debtor TEXT,
    ADD COLUMN settlement_creditor TEXT;

UPDATE dns_batch_entries
SET settlement_debtor = debtor,
    settlement_creditor = creditor;

ALTER TABLE dns_batch_entries
    ALTER COLUMN settlement_debtor SET NOT NULL,
    ALTER COLUMN settlement_creditor SET NOT NULL;
