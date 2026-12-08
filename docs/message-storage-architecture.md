# Message Storage & Canonical XML Archive Architecture

## Overview

In an ISO 20022 instant clearing switch, **canonical XML** is the source of truth on the interbank rail (for XSD schema compliance, XMLDSig non-repudiation signatures, and regulatory archiving), while **camelCase JSON** is often preferred by modern participant gateways and internal bank services.

Rather than storing large XML payloads directly in PostgreSQL transactional tables, the switch separates:
1. **Structured / JSON metadata** in PostgreSQL (`JSONB` + SHA-256 digests).
2. **Raw & canonical ISO 20022 XML blobs** in object storage (S3, Azure Blob Storage, or MinIO).

---

## Edge vs. Switch Responsibility

```mermaid
flowchart LR
    FNB["Participant Bank (e.g. FNB)"] -->|"JSON or XML"| GW["switch-api (Edge / Gateway)"]
    GW -->|"JSON -> Canonical XML (iso20022-codec)"| BLOB[("Object Storage (S3 / MinIO)")]
    GW -->|"JSONB + xml_blob_uri + xml_sha256"| PG[("PostgreSQL (clearing_messages)")]
    GW -->|"Canonical XML"| CORE["switch-domain / Creditor Dispatch"]
```

- **Participant sends JSON:**
  1. `switch-api` stores the inbound JSON in `clearing_messages.payload_json` (`JSONB`).
  2. `iso20022-codec` converts the JSON DTO into canonical ISO 20022 XML.
  3. The canonical XML is uploaded to object storage, and its URI (`xml_blob_uri`) and SHA-256 digest (`xml_sha256`) are persisted in PostgreSQL.
  4. Downstream forwarding (`creditor.rs`) and XMLDSig signing use the canonical XML.

- **Participant sends XML:**
  1. The XML payload is uploaded to object storage (ideally with S3 Object Lock / WORM retention).
  2. `clearing_messages` records `inbound_format = 'xml'`, `xml_blob_uri`, and `xml_sha256` (`payload_json` remains `NULL` unless normalized JSON indexing is desired).

---

## Proposed PostgreSQL Schema (`clearing_messages`)

```sql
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
```

### Benefits
- **Low-latency WAL commits:** Hot PostgreSQL tables (`clearing_positions`, `clearing_payments`, `clearing_journal`) stay compact.
- **Fast SQL querying:** JSON submissions can be indexed and queried with PostgreSQL `JSONB` operators without parsing XML at read time.
- **Tamper-evident auditability:** Storing `xml_sha256` in PostgreSQL alongside an immutable S3/Blob URI proves the archived XML has not been altered.

---

## Supported ISO 20022 Schemas

| Message | XSD Schema | Purpose |
| --- | --- | --- |
| `pacs.008` | `schemas/pacs.008.001.11.xsd`, `.13.xsd`, `.14.xsd` | FI-to-FI Customer Credit Transfer |
| `pacs.002` | `schemas/pacs.002.001.16.xsd` | FI-to-FI Payment Status Report |
| `pacs.004` | `pacs.004.001.14` (codec) | Payment Return (settled funds reversal) |
| `camt.053` | `schemas/camt.053.001.14.xsd` | Bank-to-Customer Statement (DNS batch close) |
