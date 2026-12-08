# Security Policy

## Supported Versions

| Version | Supported          |
| ------- | ------------------ |
| `main`  | :white_check_mark: |

## Built-in Security Controls

- **Transport & Participant Identity:** Optional mTLS enforcement binding the client certificate to the submitting participant (`DbtrAgt` / `CdtrAgt`).
- **Payload Integrity:** Optional XMLDSig signature verification for inbound ISO 20022 payloads.
- **Admin Endpoint Protection:** Bearer / header API key authentication for participant administration routes when `ADMIN_API_KEY` is configured.
- **Gateway Hardening:** Configurable maximum request body limits (`MAX_BODY_BYTES`) and per-gateway rate limiting (`RATE_LIMIT_RPS`).
- **Auditability:** SHA-256 hashing of canonical XML payloads and immutable double-entry ledger postings.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report security issues privately by using GitHub's **Private Vulnerability Reporting** ("Security" tab -> "Report a vulnerability") or by contacting the repository maintainer directly. Include steps to reproduce, affected components, and potential impact.
