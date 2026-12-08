ALTER TABLE clearing_messages
    DROP CONSTRAINT clearing_messages_message_type_check;

ALTER TABLE clearing_messages
    ADD CONSTRAINT clearing_messages_message_type_check
    CHECK (message_type IN ('pacs.008', 'pacs.004', 'pacs.002', 'camt.053', 'pacs.009', 'camt.056', 'camt.029'));

CREATE TABLE recall_dispatch_jobs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    case_id TEXT NOT NULL UNIQUE REFERENCES payment_recalls (case_id),
    content_type TEXT NOT NULL CHECK (content_type IN ('application/xml', 'application/json')),
    payload TEXT NOT NULL,
    endpoint_url TEXT NOT NULL,
    deadline_at TIMESTAMPTZ NOT NULL,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX recall_dispatch_jobs_due ON recall_dispatch_jobs (next_attempt_at, id);
