ALTER TABLE clearing_payments
    ADD COLUMN return_reason TEXT;

ALTER TABLE clearing_payments
    DROP CONSTRAINT clearing_payments_state_check;

ALTER TABLE clearing_payments
    ADD CONSTRAINT clearing_payments_state_check
    CHECK (state IN ('pending', 'reserved', 'settled', 'rejected', 'returned'));

ALTER TABLE clearing_journal
    DROP CONSTRAINT clearing_journal_phase_check;

ALTER TABLE clearing_journal
    ADD CONSTRAINT clearing_journal_phase_check
    CHECK (phase IN ('reservation', 'finalization', 'return'));
