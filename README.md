# ⚡ Clearing House (RapidSwitch) — ISO 20022 Instant Clearing & Settlement Engine

[![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org)
[![ISO 20022](https://img.shields.io/badge/ISO%2020022-pacs.008%20%7C%20pacs.002%20%7C%20pacs.004-blue.svg)](https://www.iso20022.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

A high-throughput, deterministic **Automated Clearing House (ACH) & Instant Payments Switch** built in Rust, modeled after modern real-time ISO 20022 clearing engines.

Clearing House sits between participating financial institutions (`DbtrAgt` and `CdtrAgt`), enforcing scheme validation rules, managing prefunded liquidity pools, clearing **ISO 20022** credit transfers in real time, and maintaining an immutable double-entry audit ledger.

---

## 🏗 Architecture & Clearing Flow

The switch separates network I/O and XML codec parsing from a deterministic, single-writer clearing core to eliminate lock contention and guarantee strict ACID invariants.

```text
+------------------+       pacs.008 (XML)       +-----------------------------------+
|  Debtor Bank     | -------------------------> |           switch-api              |
|  (e.g. BANKUS33) | <------------------------- |     (Axum / TLS / Rate Limit)     |
+------------------+       pacs.002 (XML)       +-----------------------------------+
                                                                  |
                                                                  v
                                                +-----------------------------------+
                                                |         iso20022-codec            |
                                                |  (Zero-copy quick-xml & XSD check)|
                                                +-----------------------------------+
                                                                  |
                                                                  v
+------------------+                            +-----------------------------------+
|  Creditor Bank   | <----- pacs.008 (Fwd) ---- |           switch-domain           |
|  (e.g. BANKGB2L) | ------ pacs.002 (ACSC) --> |  • Idempotency Guard              |
+------------------+                            |  • Scheme & Proxy Validation      |
                                                |  • Liquidity Reservation Engine   |
                                                +-----------------------------------+
                                                                  |
                                                                  v
                                                +-----------------------------------+
                                                |      PostgreSQL Audit Ledger      |
                                                | (Double-Entry + Raw XML Archive)  |
                                                +-----------------------------------+
```

### Transaction Lifecycle (State Machine)

1. **Ingestion & Validation:** Parses inbound `pacs.008.001.14` XML (or camelCase JSON DTOs), validates schema constraints, enforces currency and instant-rail transaction caps, and verifies `MsgId` / `EndToEndId` idempotency.
2. **Liquidity Reservation:** Atomically reserves funds from the Debtor Bank's prefunded settlement position (`Pending` $\rightarrow$ `Reserved`). Insufficient liquidity immediately triggers a `pacs.002` rejection (`RJCT` — ISO Reason Code `AM04`).
3. **Forwarding & Finality:** Routes the instruction to the Creditor Bank (`CdtrAgt`). Upon receiving `ACSC` (Accepted Settlement Completed), the reserved liquidity is settled to the Creditor Bank's position (`Settled`).
4. **Timeout & Reversal:** Downstream timeouts or negative acknowledgments automatically release reserved funds and emit a `pacs.004` Payment Return.

---

## ✨ Key Engineering Highlights

* **Type-Driven Financial Correctness:** Leverages Rust's newtype pattern (`ParticipantBic`, `EndToEndId`, `Currency`) and fixed-point decimal arithmetic (`rust_decimal`)—making floating-point rounding bugs and invalid financial state transitions unrepresentable at compile time.
* **Idempotent by Design:** Replay attacks or network retries sharing an `EndToEndId` return the cached canonical `pacs.002` status report without re-evaluating liquidity or double-posting ledger entries.
* **Zero `unwrap()` in Production Paths:** Structured domain error hierarchies (`thiserror`) map cleanly to standard ISO 20022 External Status Reason Codes (`AM04`, `AC01`, `DU03`, `AB05`).
* **Non-Repudiation Audit Trail:** Every raw inbound and outbound XML payload is SHA-256 hashed and persisted alongside double-entry ledger postings in PostgreSQL via compile-time verified `sqlx` queries.

---

## 📦 Workspace Structure

```text
clearing-house/
├── crates/
│   ├── switch-domain/      # Deterministic clearing engine, state machine, liquidity pool, DNS & proxy types
│   ├── iso20022-codec/     # quick-xml/serde models for pacs.008, pacs.002, pacs.004, pacs.009, pacs.028, camt.056, camt.029, camt.053
│   ├── switch-postgres/    # PostgreSQL ledger, dispatch, alias, DNS, recall, and archive repositories
│   ├── switch-app/         # Application services, config loading, XMLDSig, and S3/RustFS archiving
│   ├── switch-api/         # Axum HTTP gateway, mTLS/API-key security, rate limiting, and routes
│   └── participant-sim/    # Debtor/creditor simulator CLI & chaos payload generator
├── docs/                   # Architecture & ISO 20022 payment flow documentation
├── http/                   # HTTP client request collections for all endpoints
├── schemas/                # Official ISO 20022 XSD definitions for validation
├── migrations/             # PostgreSQL migrations for positions, postings, DNS batches, recalls, and archive
└── benches/                # Criterion microbenchmarks for clearing core & XML/JSON codec
```

---

## 🚀 Getting Started

### Prerequisites

* Rust `1.85+` (`rustup update`, required for Rust 2024 edition)
* Docker & Docker Compose (for PostgreSQL)

### 1. Start PostgreSQL

```bash
docker compose up -d postgres
```

### 2. Run the Clearing Switch

Copy `.env.example` to `.env` for the default Compose configuration, or
set `DATABASE_URL` in the process environment. The gateway applies migrations
at startup.

```bash
cargo run --release --bin switch-api
```

### 3. Run the loopback creditor simulator

Start the simulator in one terminal:

```powershell
cargo run --bin participant-sim -- creditor --bic BANKGB2L --port 8081 --outcome accept
```

Start the gateway in another terminal with forwarding enabled:

```powershell
$env:CREDITOR_SIM_PORT = "8081"
cargo run --bin switch-api
```

Submit a payment from `requests.http` with a fresh end-to-end ID. The first
submission returns `ACCP`, and an identical retry after the simulator replies
returns `ACSC`. Restart the simulator with `--outcome reject` or
`--outcome timeout` and use a fresh end-to-end ID to exercise release. A timeout
returns `RJCT/AB05` on retry after the three-second acknowledgment deadline.
The simulator replies with `pacs.002.001.16` XML, and the gateway keeps its
existing XML and JSON response formats for callers.

---

## 📊 Performance Benchmarks

Target throughput & latency profile (to be measured locally using `criterion` with release profile and LTO enabled):

| Operation | Throughput | p50 Latency | p99 Latency |
| --- | --- | --- | --- |
| `pacs.008` XML Deserialization + Validation | ~145,000 msg/s | 6.4 µs | 11.2 µs |
| In-Memory Liquidity Reservation & Clearing | ~420,000 tx/s | 2.1 µs | 4.8 µs |
| End-to-End Clearing (with Postgres WAL commit) | ~18,500 tx/s | 1.8 ms | 4.3 ms |

*(Run `cargo bench` to measure on your hardware; numbers above are illustrative targets.)*

---

## 🧪 Testing & Verification

```bash
# Run unit tests, state machine invariant tests, and idempotency checks
cargo test --workspace

# Run strict linter and formatting checks
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Provision participant positions in the payment currency before using
`requests.http`. The gateway returns `ACCP` for a reservation, `ACSC` after
settlement commits, and `RJCT` for a scheme rejection. Forwarding is enabled
for new submissions when `CREDITOR_SIM_PORT` is set. The gateway saves the
forwarding job and its three-second deadline with the reservation. After a
restart it resumes queued jobs automatically, using the same dispatch ID on
each attempt. Expired jobs release funds even if the simulator is offline.
Reservations created before migration 0002 can be queued by resubmitting
the original payment with forwarding enabled.

To run the database tests, set `DATABASE_URL` to a local PostgreSQL database
using a role with permission to create test databases, then run:

```bash
cargo test --workspace -- --include-ignored
```

---

## 🗺 Roadmap

* [x] Workspace & crate skeleton (`switch-domain`, `iso20022-codec`, `switch-api`, `participant-sim`)
* [x] Core `pacs.008` / `pacs.002` / `pacs.004` / `pacs.028` / `camt.056` / `camt.029` / `pacs.009` real-time clearing & recall state machine
* [x] Prefunded settlement liquidity pool & `AM04` rejection handling
* [x] Proxy / Alias Resolution Service (Mobile number / Email / PayID $\rightarrow$ BIC + Account)
* [x] Deferred Net Settlement (DNS) batch window mode with `camt.053` statements
* [x] mTLS participant authentication & XMLDSig payload signing

---

## 📄 License

Distributed under the MIT License. See `LICENSE` for more information.
