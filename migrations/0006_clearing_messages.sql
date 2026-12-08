CREATE TABLE clearing_messages (
    debtor TEXT NOT NULL,
    end_to_end_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    message_type TEXT NOT NULL CHECK (message_type IN ('pacs.008', 'pacs.004', 'pacs.002', 'camt.053')),
    inbound_format TEXT NOT NULL CHECK (inbound_format IN ('json', 'xml')),
    payload_json JSONB,
    xml_blob_uri TEXT,
    xml_sha256 TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (debtor, end_to_end_id, message_type)
);

CREATE INDEX idx_clearing_messages_message_id ON clearing_messages (message_id);
CREATE INDEX idx_clearing_messages_type_created ON clearing_messages (message_type, created_at DESC);
