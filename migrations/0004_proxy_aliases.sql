CREATE TABLE proxy_aliases (
    alias_type TEXT NOT NULL CHECK (alias_type IN ('mobile', 'email', 'payid')),
    alias_value TEXT NOT NULL,
    bic TEXT NOT NULL,
    account_id TEXT NOT NULL,
    display_name TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (alias_type, alias_value)
);
