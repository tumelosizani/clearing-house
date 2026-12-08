# Lightweight In-Process Flow Coordinator

This document describes how to structure a lightweight, in-process flow coordinator inside `switch-app` if Clearing House grows beyond simple request-response clearing into multi-step pre-clearing checks or multi-message payment sagas.

## Why In-Process (and Not a Separate Flow Engine)

Instant payment clearing operates under tight latency SLAs (e.g., the 3-second dispatch deadline in `creditor_dispatch_jobs`). Introducing an external workflow engine or a separate flow-manager daemon adds network hops, operational overhead, and a second source of truth alongside PostgreSQL.

An **in-process flow coordinator** keeps orchestration inside `switch-app` as stateless Rust structs while relying on **PostgreSQL as the single source of truth** for payment state, balance reservations, and outbox jobs.

---

## Responsibility Boundaries

```text
switch-api (HTTP routes & background workers)
   │
   ▼
switch-app::flows (stateless coordinator: sequences steps & transitions)
   ├──► switch-app::services (XMLDSig, ISO 20022 parse, archive, participant routing)
   ├──► switch-domain        (pure Payment / Balance / SettlementState rules)
   └──► switch-postgres      (atomic ClearingStore tx + outbox tables)
```

| Layer | Responsibility |
| :--- | :--- |
| `switch-api` | HTTP transport, mTLS/rate-limit middleware, encoding `StatusOutcome` to `pacs.002`, and running background outbox workers (e.g. `creditor::run`). |
| `switch-app::flows` | Orchestrates the ordered steps of a business flow (`CreditTransferFlow`, `ReturnFlow`, `RecallFlow`) without holding state in memory. |
| `switch-app::services` | Stateless protocol & integration steps: XMLDSig verification, ISO 20022 decoding, archiving (`MessageArchiver`), and participant routing (`ParticipantService`). |
| `switch-domain` | Pure domain state machine and fixed-point balance math (`Payment`, `Balance`, `SettlementState`, `Rejection`). |
| `switch-postgres` | Atomic ACID persistence (`ClearingStore`) and durable outbox queues (`DispatchQueue` / `creditor_dispatch_jobs`). |

---

## How It Works

Each flow splits into two stateless phases connected by PostgreSQL:

1. **Phase 1 — Synchronous Intake (inside the HTTP request):**
   - Verifies transport/message security, decodes the ISO 20022 payload, and archives it.
   - Runs any read-only or external pre-clearing checks (routing, alias resolution, limits, or optional screening) **before** opening a ledger transaction.
   - Commits a **single ACID transaction** in `ClearingStore` to reserve funds, persist `SettlementState::Reserved`, and enqueue an outbox job.
2. **Phase 2 — Asynchronous Continuation (driven by workers & callbacks):**
   - A background worker claims due outbox jobs via `FOR UPDATE SKIP LOCKED`.
   - On creditor `pacs.002` response or `deadline_at` expiration, the worker calls the coordinator's continuation method (`on_creditor_response` or `on_timeout`), which executes the next atomic `ClearingStore` transition and deletes the outbox job.

### Sequence Diagram

```mermaid
sequenceDiagram
    participant Debtor as Debtor Bank
    participant API as API Gateway
    participant Flow as Flow Coordinator
    participant DB as PostgreSQL
    participant Worker as Background Worker
    participant Creditor as Creditor Bank

    rect rgb(235, 245, 255)
        note over Debtor,DB: Step 1 — Receive & Reserve (Fast, inside HTTP request)
        Debtor->>API: Send pacs.008 payment
        API->>Flow: Start payment flow
        Flow->>Flow: Verify signature & check routing
        Flow->>DB: Save payment (Reserved) + reserve funds + queue job
        DB-->>Flow: Saved
        Flow-->>API: Pending (ACSP)
        API-->>Debtor: 202 Accepted (pacs.002)
    end

    rect rgb(240, 250, 240)
        note over DB,Creditor: Step 2 — Deliver & Finish (Async in background)
        Worker->>DB: Pick up queued job
        Worker->>Creditor: Forward pacs.008

        alt Creditor accepts or rejects
            Creditor-->>Worker: Return pacs.002
            Worker->>Flow: Handle creditor response
            Flow->>DB: Settle or refund funds + delete job
        else No response within 3 seconds
            Worker->>Flow: Handle timeout
            Flow->>DB: Refund debtor + mark Timeout + delete job
        end
    end
```

### Payment State Flow

```mermaid
flowchart TD
    A(["Payment arrives (pacs.008)"]) --> B{"Valid signature, routing & limits?"}
    B -- "No" --> C["Reject immediately (no ledger change)"]
    B -- "Yes" --> D["Reserve debtor funds & queue job"]
    D --> E(["State: Reserved"])

    E -->|"Creditor accepts"| F["Settle: pay creditor"]
    E -->|"Creditor rejects"| G["Refund: return funds to debtor"]
    E -->|"3s timeout"| H["Timeout: return funds to debtor"]
```

---

## Code Pattern in `switch-app`

Keep coordinators as plain, strongly typed structs with `async fn` methods rather than dynamic trait-object DAGs:

```rust
#[derive(Clone)]
pub struct CreditTransferFlow {
    pub clearing: ClearingStore,
    pub participants: Option<ParticipantService>,
    pub xmldsig: Option<XmlDsigVerifier>,
    pub archiver: Option<MessageArchiver>,
    pub creditor_port: Option<NonZeroU16>,
}

impl CreditTransferFlow {
    /// Phase 1: intake -> pre-clearing -> atomic reserve + outbox enqueue.
    pub async fn start(
        &self,
        body: &str,
        format: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<StatusOutcome, AppError> {
        // 1. Verify XMLDSig, decode pacs.008, verify mTLS sender, archive
        // 2. Run pre-clearing checks (routing, limits, optional screening)
        // 3. Single ClearingStore tx: reserve + enqueue dispatch job
        todo!()
    }

    /// Phase 2a: creditor returned pacs.002.
    pub async fn on_creditor_response(
        &self,
        key: &PaymentKey,
        status: TransactionStatus,
    ) -> Result<(), AppError> {
        // Atomic ClearingStore transition guarded on SettlementState::Reserved
        todo!()
    }

    /// Phase 2b: dispatch deadline expired before creditor confirmed.
    pub async fn on_timeout(&self, key: &PaymentKey) -> Result<(), AppError> {
        // Atomic ClearingStore timeout release guarded on SettlementState::Reserved
        todo!()
    }
}
```

---

## Design Rules

1. **No in-memory timers or workflow state:** Never use `tokio::spawn` + `sleep` to wait for downstream steps. Store deadlines (`deadline_at`) and retry schedules (`next_attempt_at`) in PostgreSQL outbox tables so restarts and crashes recover automatically when leases expire.
2. **No external I/O inside `ClearingStore` transactions:** Run routing, alias lookups, or external screening *before* opening the reservation transaction, or asynchronously *after* commit via an outbox consumer.
3. **Idempotent continuations:** Every Phase 2 handler must guard its DB update on the expected `SettlementState` (e.g., `Reserved`) so racing callbacks and timeouts or worker retries are safe no-ops.
4. **Extract only when needed:** `PaymentService` in `crates/switch-app/src/services/payments.rs` already handles the current `pacs.008` / `pacs.004` / `pacs.028` flows cleanly. Introduce `switch-app::flows` when adding multi-step pre-clearing pipelines (e.g., alias lookup, centralized sanctions/velocity checks) or multi-message sagas (e.g., `camt.056` recalls, multi-leg settlement).
