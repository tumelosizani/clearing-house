use rust_decimal::Decimal;
use sqlx::PgPool;
use switch_domain::{
    Balance, ClearingError, Currency, DnsBatch, EndToEndId, ParticipantId, PaymentInstruction,
    PaymentKey, SettlementState, SwitchError,
};

use crate::{StorageError, clearing::write_balance};

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct DnsStatementRow {
    pub participant: String,
    pub currency: String,
    pub opening_available: Decimal,
    pub closing_available: Decimal,
    pub net_delta: Decimal,
}

#[derive(Debug, Clone)]
pub struct DnsStore {
    pool: PgPool,
}

impl DnsStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn submit_dns(
        &self,
        batch_id: &str,
        instruction: PaymentInstruction,
    ) -> Result<(), StorageError> {
        let settlement_debtor = instruction.key.debtor.clone();
        let settlement_creditor = instruction.creditor.clone();
        self.submit_dns_with_settlement(
            batch_id,
            instruction,
            &settlement_debtor,
            &settlement_creditor,
        )
        .await
    }

    pub async fn submit_dns_with_settlement(
        &self,
        batch_id: &str,
        instruction: PaymentInstruction,
        settlement_debtor: &ParticipantId,
        settlement_creditor: &ParticipantId,
    ) -> Result<(), StorageError> {
        instruction.validate()?;
        let mut tx = self.pool.begin().await?;
        let status = sqlx::query_scalar::<_, String>(
            "INSERT INTO dns_batches (batch_id, currency, status)
             VALUES ($1, $2, 'open')
             ON CONFLICT (batch_id) DO UPDATE SET batch_id = dns_batches.batch_id
             RETURNING status",
        )
        .bind(batch_id)
        .bind(&instruction.currency.0)
        .fetch_one(&mut *tx)
        .await?;
        if status != "open" {
            return Err(ClearingError::InvalidState(SettlementState::Settled).into());
        }

        let inserted = sqlx::query(
            "INSERT INTO dns_batch_entries (
                batch_id, debtor, end_to_end_id, creditor,
                settlement_debtor, settlement_creditor, amount
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (batch_id, debtor, end_to_end_id) DO NOTHING",
        )
        .bind(batch_id)
        .bind(instruction.key.debtor.as_str())
        .bind(&instruction.key.end_to_end_id.0)
        .bind(instruction.creditor.as_str())
        .bind(settlement_debtor.as_str())
        .bind(settlement_creditor.as_str())
        .bind(instruction.amount)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(ClearingError::from(SwitchError::DuplicateTransaction(
                instruction.key.end_to_end_id.0,
            ))
            .into());
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn close_dns_batch(
        &self,
        batch_id: &str,
    ) -> Result<Vec<DnsStatementRow>, StorageError> {
        let mut tx = self.pool.begin().await?;
        let batch = sqlx::query_as::<_, (String, String)>(
            "SELECT currency, status FROM dns_batches WHERE batch_id = $1 FOR NO KEY UPDATE",
        )
        .bind(batch_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ClearingError::UnknownPayment)?;

        if batch.1 == "settled" {
            let existing = sqlx::query_as::<_, DnsStatementRow>(
                "SELECT participant, currency, opening_available, closing_available, net_delta
                 FROM dns_batch_statements WHERE batch_id = $1 ORDER BY participant",
            )
            .bind(batch_id)
            .fetch_all(&mut *tx)
            .await?;
            tx.commit().await?;
            return Ok(existing);
        }

        let currency = Currency(batch.0);
        let entries = sqlx::query_as::<_, (String, String, String, Decimal)>(
            "SELECT settlement_debtor, end_to_end_id, settlement_creditor, amount
             FROM dns_batch_entries WHERE batch_id = $1 ORDER BY debtor, end_to_end_id",
        )
        .bind(batch_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut dns = DnsBatch::default();
        for (debtor, e2e, creditor, amount) in entries {
            if debtor == creditor {
                continue;
            }
            dns.enqueue(PaymentInstruction {
                key: PaymentKey {
                    debtor: ParticipantId::new(debtor).map_err(ClearingError::from)?,
                    end_to_end_id: EndToEndId(e2e),
                },
                creditor: ParticipantId::new(creditor).map_err(ClearingError::from)?,
                currency: currency.clone(),
                amount,
            })?;
        }
        let positions = dns.net_positions();
        if positions.is_empty() {
            return Err(ClearingError::InvalidAmount.into());
        }

        let participants: Vec<&str> = positions.iter().map(|p| p.participant.as_str()).collect();
        let locked = sqlx::query_as::<_, (String, Decimal, Decimal)>(
            "SELECT participant, available, reserved FROM clearing_positions
             WHERE currency = $1 AND participant = ANY($2)
             ORDER BY participant FOR NO KEY UPDATE",
        )
        .bind(&currency.0)
        .bind(&participants)
        .fetch_all(&mut *tx)
        .await?;
        if locked.len() != positions.len() {
            return Err(ClearingError::UnknownPosition.into());
        }

        let mut statements = Vec::with_capacity(positions.len());
        for (pos, (_, available, reserved)) in positions.iter().zip(locked.into_iter()) {
            let bal = Balance {
                available,
                reserved,
            };
            let updated = if pos.net_delta >= Decimal::ZERO {
                bal.credit(pos.net_delta)?
            } else {
                bal.debit(pos.net_delta.abs())?
            };
            write_balance(&mut tx, &pos.participant, &currency, updated).await?;
            sqlx::query(
                "INSERT INTO dns_batch_statements
                 (batch_id, participant, currency, opening_available, closing_available, net_delta)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(batch_id)
            .bind(pos.participant.as_str())
            .bind(&currency.0)
            .bind(available)
            .bind(updated.available)
            .bind(pos.net_delta)
            .execute(&mut *tx)
            .await?;

            statements.push(DnsStatementRow {
                participant: pos.participant.as_str().to_string(),
                currency: currency.0.clone(),
                opening_available: available,
                closing_available: updated.available,
                net_delta: pos.net_delta,
            });
        }

        sqlx::query(
            "UPDATE dns_batches SET status = 'settled', closed_at = CURRENT_TIMESTAMP
             WHERE batch_id = $1",
        )
        .bind(batch_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(statements)
    }

    pub async fn get_dns_statement(
        &self,
        batch_id: &str,
        participant: &ParticipantId,
    ) -> Result<Option<DnsStatementRow>, StorageError> {
        let row = sqlx::query_as::<_, DnsStatementRow>(
            "SELECT participant, currency, opening_available, closing_available, net_delta
             FROM dns_batch_statements WHERE batch_id = $1 AND participant = $2",
        )
        .bind(batch_id)
        .bind(participant.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }
}
