# ISO 20022 Clearing Flow & Message Roadmap

This document describes the current payment processing flow in the Clearing House switch, walks through an end-to-end **FNB → ABSA** payment, and outlines recommended ISO 20022 messages to add next.

---

## 1. Current Switch Architecture & Flow

The `switch-api` gateway exposes HTTP endpoints backed by `switch-app` services, `switch-domain` clearing rules, `iso20022-codec` XML/JSON codecs, and `switch-postgres` persistence:

1. **Startup**: `switch-api` connects to PostgreSQL, runs migrations, optionally seeds participants from `PARTICIPANTS_CONFIG` (or `participants.toml`), configures optional XMLDSig verification (`REQUIRE_XMLDSIG`), message archiving, `ADMIN_API_KEY`, `MAX_BODY_BYTES`, and `RATE_LIMIT_RPS`, spawns the background creditor dispatch worker, and listens on `0.0.0.0:8080` (with optional mTLS).
2. **Instant Payment (`POST /v1/pacs008`)**: Negotiates XML/JSON, verifies mTLS BIC and optional XMLDSig, resolves participant routing, reserves liquidity in PostgreSQL (`Reserved`), queues a creditor dispatch job, and returns a synchronous `pacs.002` (`ACCP` or `RJCT`).
3. **Asynchronous Creditor Dispatch**: A background worker polls `DispatchQueue`, POSTs the `pacs.008` to the creditor's endpoint URL (or `CREDITOR_SIM_PORT`), and finalizes the payment based on the creditor's XML `pacs.002` response (`Settled`, `Rejected`, or `AB05` timeout).
4. **Returns (`POST /v1/pacs004`)**: Reverses a `Settled` payment to `Returned` and replies with `pacs.002` (`ACSC` or `RJCT`).
5. **Status Queries (`POST /v1/pacs028` & `GET /v1/payments/{debtor}/{end_to_end_id}`)**:
   - `POST /v1/pacs028` accepts an ISO 20022 `pacs.028.001.07` (`FIToFIPaymentStatusRequest`) in XML or camelCase JSON and returns a `pacs.002` status report.
   - `GET /v1/payments/{debtor}/{end_to_end_id}` returns the current payment state as JSON (`PaymentView`) or XML (`pacs.002`).
6. **Supporting Flows**:
   - **Deferred Net Settlement (DNS)**: `POST /v1/dns/pacs008`, `POST /v1/dns/batches/close`, and `GET /v1/dns/batches/{batch_id}/camt053`.
   - **Proxy Aliases**: `POST /v1/aliases` and `GET /v1/aliases/resolve`.
   - **Participants & Positions (Admin)**: `/v1/participants` endpoints for registration, updates, and opening/crediting currency positions.

---

## 2. End-to-End Example: FNB → ABSA Instant Payment

To process an instant payment from **FNB** (debtor bank, e.g. `FIRNZAJJ`) to **ABSA** (creditor bank, e.g. `ABSAZAJJ`), the full lifecycle uses **`pacs.008`** and **`pacs.002`** (plus **`pacs.004`** if a settled payment is returned).

### Prerequisites

1. **Participants Registered**: Both FNB and ABSA must be registered and active (via `participants.toml` or `POST /v1/participants`), or mapped via indirect-to-direct settlement routing. ABSA must have a creditor callback `endpoint_url` (or `CREDITOR_SIM_PORT` for local simulation).
2. **Funded Position**: FNB must have an open position in the payment currency (e.g. `ZAR`) with sufficient `available` balance (`POST /v1/participants/{id}/positions` and `/positions/credit`).

### Message Sequence

```text
FNB (FIRNZAJJ)                Clearing Switch                 ABSA (ABSAZAJJ)
     |                               |                               |
     |--- 1. POST /v1/pacs008 ------>|                               |
     |    (pacs.008 credit transfer) |                               |
     |                               |-- reserve FNB funds           |
     |<-- 2. pacs.002 (ACCP) --------|-- enqueue dispatch job        |
     |                               |                               |
     |                               |--- 3. POST pacs.008 --------->|
     |                               |<-- 4. pacs.002 (XML) ---------|
     |                               |-- settle or release funds     |
     |                               |                               |
     |--- 5. POST /v1/pacs028 ------>|                               |
     |    (or GET /v1/payments/...)  |                               |
     |<-- pacs.002 / PaymentView ----|                               |
```

1. **FNB → Switch (`pacs.008`)**: FNB sends `POST /v1/pacs008` with a `pacs.008` (`FIToFICustomerCreditTransfer` — `.001.11`, `.001.13`, or `.001.14` in XML, or camelCase JSON):
   - `GrpHdr.MsgId` and `GrpHdr.NbOfTxs` (`"1"`)
   - `CdtTrfTxInf.PmtId.EndToEndId` (unique per debtor for idempotency)
   - `CdtTrfTxInf.IntrBkSttlmAmt` + `Ccy` (e.g. `150.00` `ZAR`)
   - `CdtTrfTxInf.DbtrAgt.FinInstnId.BICFI` → `FIRNZAJJ`
   - `CdtTrfTxInf.CdtrAgt.FinInstnId.BICFI` → `ABSAZAJJ`
   - `Dbtr` and `Cdtr` party details
2. **Switch → FNB (`pacs.002`)**:
   - **Success**: Moves FNB funds from `available` to `reserved` (`Reserved`), queues the dispatch job, and returns `pacs.002` with status `ACCP` (`AcceptedCustomerProfile`).
   - **Failure**: Returns `pacs.002` with status `RJCT` (`Rejected`) and an ISO reason code (e.g. `AM04` insufficient liquidity, `DU03` duplicate `EndToEndId`, `AC01` invalid participant).
3. **Switch → ABSA (`pacs.008`)**: The background worker `POST`s the `pacs.008` payload to ABSA's configured endpoint with `Accept: application/xml`.
4. **ABSA → Switch (`pacs.002` XML)**: ABSA responds with an XML `pacs.002`:
   - **Accept**: Consumes FNB's reserved funds, credits ABSA's `available` balance, and marks the payment `Settled`.
   - **Reject**: Releases FNB's reserved funds back to `available` and marks the payment `Rejected`.
   - **Timeout**: Retries until `remaining_ms <= 0`, then marks the payment `Rejected` (`AB05`) and releases FNB's reserved funds.
5. **Status Check (`POST /v1/pacs028` or `GET /v1/payments/{debtor}/{end_to_end_id}`)**: FNB or ABSA queries final settlement status using a `pacs.028.001.07` request (receiving `pacs.002` XML or JSON; see [06-payment-status-requests.http](file:///c:/Users/tumel/RustroverProjects/clearing-house/http/06-payment-status-requests.http)) or the REST `GET` endpoint (receiving JSON `PaymentView` or XML `pacs.002`).

### Optional Flows

- **Return a Settled Payment (`pacs.004.001.14` / `pacs.004.001.15`)**: If ABSA needs to return a `Settled` payment (e.g. closed account `AC04`), ABSA sends `pacs.004` to `POST /v1/pacs004` (see [03-returns.http](file:///c:/Users/tumel/RustroverProjects/clearing-house/http/03-returns.http)). The switch reverses the balances, marks the payment `Returned`, and replies with `pacs.002` (`ACSC`).
- **Debtor-Initiated Payment Recall (`camt.056.001.12` + `camt.029.001.14`)**: FNB sends `camt.056` to `POST /v1/camt056` (receiving `camt.029` `PDCR`). If ABSA has an `endpoint_url`, the switch pushes canonical `camt.056` XML in the background; otherwise ABSA queries `GET /v1/recalls/{case_id}` and responds via `POST /v1/camt029` (`CNCL` to return funds, or `RJCR` to reject; see [07-payment-recalls.http](file:///c:/Users/tumel/RustroverProjects/clearing-house/http/07-payment-recalls.http)).
- **FI-to-FI Credit Transfer (`pacs.009.001.13`)**: Banks transfer liquidity or settle DNS net obligations via `POST /v1/pacs009` (with optional `SETTLEMENT_AUTHORITY_BIC` for central-bank funding/defunding; see [08-fi-transfers.http](file:///c:/Users/tumel/RustroverProjects/clearing-house/http/08-fi-transfers.http)).
- **Deferred Net Settlement (DNS)**: FNB submits `pacs.008` to `POST /v1/dns/pacs008`, the batch is netted via `POST /v1/dns/batches/close`, and `camt.053` statements are retrieved from `GET /v1/dns/batches/{batch_id}/camt053`.
- **Canonical XML Archiving (`MessageArchiver`)**: When `S3_ENDPOINT` is configured, `pacs.008`, `pacs.004`, `pacs.009`, `camt.056`, and `camt.029` payloads are archived as canonical XML in S3 (converting JSON inputs to canonical XML) and indexed with SHA-256 hashes in `clearing_messages`.

---

## 3. Recommended ISO 20022 Messages to Add

Currently supported in `iso20022-codec`: `pacs.008`, `pacs.002`, `pacs.004` (`.14` & `.15`), `pacs.009`, `pacs.028`, `camt.056`, `camt.029`, and `camt.053`.

### Medium Priority (Real-Time Notifications & Envelopes)

- **`camt.054` (`BankToCustomerDebitCreditNotification`)**: Real-time debit/credit notifications for instant settlement (complementing batch `camt.053`).
- **`head.001` (`BusinessApplicationHeader` / BAH)**: Standardizes `From`/`To` BIC routing, `MsgDefIdr`, `BizMsgIdr`, and XMLDSig placement outside the payment body.
- **`admi.002` (`MessageReject`)**: Standard ISO 20022 technical rejection for malformed/unparseable payloads before domain processing.

### Optional / Product Extensions

- **`pain.013` + `pain.014` (Request to Pay)**: Supports pull/e-commerce flows where a creditor requests payment from a debtor to trigger a `pacs.008`.
- **`prxy.001`–`prxy.008` (Proxy Alias Directory)**: Provides an ISO 20022 XML interface over the existing REST `/v1/aliases` service.
