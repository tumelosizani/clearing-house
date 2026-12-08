use iso20022_codec::MessageFormat;
use sqlx::{PgPool, Row};
use switch_domain::{ClearingError, Payment, PaymentKey, SettlementState};

use crate::StorageError;
use crate::clearing::{load_payment, return_payment_in_tx};

pub struct RecallDispatchRequest<'a> {
    pub format: MessageFormat,
    pub payload: &'a str,
    pub endpoint_url: &'a str,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RecallDispatchJob {
    pub id: i64,
    pub case_id: String,
    pub content_type: String,
    pub payload: String,
    pub endpoint_url: String,
    pub remaining_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecallStatus {
    Pending,
    Accepted,
    Rejected,
}

impl RecallStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }

    fn from_str(value: &str) -> Result<Self, StorageError> {
        match value {
            "pending" => Ok(Self::Pending),
            "accepted" => Ok(Self::Accepted),
            "rejected" => Ok(Self::Rejected),
            _ => Err(StorageError::InvalidPayment),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallRecord {
    pub case_id: String,
    pub debtor: String,
    pub end_to_end_id: String,
    pub status: RecallStatus,
    pub reason_code: Option<String>,
    pub resolution_code: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RecallStore {
    pool: PgPool,
}

impl RecallStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create_recall(
        &self,
        case_id: &str,
        key: &PaymentKey,
        reason_code: Option<&str>,
    ) -> Result<RecallRecord, StorageError> {
        self.create_recall_with_dispatch(case_id, key, reason_code, None)
            .await
    }

    pub async fn create_recall_with_dispatch(
        &self,
        case_id: &str,
        key: &PaymentKey,
        reason_code: Option<&str>,
        dispatch: Option<RecallDispatchRequest<'_>>,
    ) -> Result<RecallRecord, StorageError> {
        let mut tx = self.pool.begin().await?;
        if let Some(existing) = load_recall_tx(&mut tx, case_id, true).await? {
            if existing.debtor == key.debtor.as_str()
                && existing.end_to_end_id == key.end_to_end_id.0
            {
                tx.commit().await?;
                return Ok(existing);
            }
            return Err(
                ClearingError::Scheme(switch_domain::SwitchError::DuplicateTransaction(
                    case_id.to_string(),
                ))
                .into(),
            );
        }

        let payment = load_payment(&mut tx, key, true)
            .await?
            .ok_or(ClearingError::UnknownPayment)?;
        if payment.state != SettlementState::Settled {
            return Err(ClearingError::InvalidState(payment.state).into());
        }

        sqlx::query(
            "INSERT INTO payment_recalls (case_id, debtor, end_to_end_id, status, reason_code)
             VALUES ($1, $2, $3, 'pending', $4)",
        )
        .bind(case_id)
        .bind(key.debtor.as_str())
        .bind(&key.end_to_end_id.0)
        .bind(reason_code)
        .execute(&mut *tx)
        .await?;

        if let Some(req) = dispatch {
            sqlx::query(
                "INSERT INTO recall_dispatch_jobs (case_id, content_type, payload, endpoint_url, deadline_at)
                 VALUES ($1, $2, $3, $4, clock_timestamp() + interval '30 seconds')
                 ON CONFLICT (case_id) DO NOTHING",
            )
            .bind(case_id)
            .bind(req.format.content_type())
            .bind(req.payload)
            .bind(req.endpoint_url)
            .execute(&mut *tx)
            .await?;
        }

        let record = load_recall_tx(&mut tx, case_id, false)
            .await?
            .ok_or(StorageError::InvalidPayment)?;
        tx.commit().await?;
        Ok(record)
    }

    pub async fn claim_dispatch(&self) -> Result<Option<RecallDispatchJob>, StorageError> {
        let job = sqlx::query_as(
            "WITH due AS (
                SELECT id FROM recall_dispatch_jobs
                WHERE next_attempt_at <= clock_timestamp()
                ORDER BY next_attempt_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
             )
             UPDATE recall_dispatch_jobs AS job
             SET next_attempt_at = CASE
                 WHEN job.deadline_at <= clock_timestamp() THEN clock_timestamp() + interval '1 second'
                 ELSE LEAST(job.deadline_at, clock_timestamp() + interval '1 second')
             END
             FROM due
             WHERE job.id = due.id
             RETURNING job.id, job.case_id, job.content_type, job.payload, job.endpoint_url,
                       GREATEST(
                           0,
                           (EXTRACT(EPOCH FROM (job.deadline_at - clock_timestamp())) * 1000)::BIGINT
                       ) AS remaining_ms",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(job)
    }

    pub async fn delete_dispatch(&self, id: i64) -> Result<(), StorageError> {
        sqlx::query("DELETE FROM recall_dispatch_jobs WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_recall(&self, case_id: &str) -> Result<Option<RecallRecord>, StorageError> {
        let mut conn = self.pool.acquire().await?;
        load_recall_tx(&mut conn, case_id, false).await
    }

    pub async fn resolve_recall(
        &self,
        case_id: &str,
        accepted: bool,
        resolution_code: Option<&str>,
    ) -> Result<(RecallRecord, Option<Payment>), StorageError> {
        let mut tx = self.pool.begin().await?;
        let existing = load_recall_tx(&mut tx, case_id, true)
            .await?
            .ok_or(ClearingError::UnknownPayment)?;

        if existing.status != RecallStatus::Pending {
            let expected = if accepted {
                RecallStatus::Accepted
            } else {
                RecallStatus::Rejected
            };
            if existing.status == expected {
                tx.commit().await?;
                return Ok((existing, None));
            }
            return Err(ClearingError::InvalidState(SettlementState::Returned).into());
        }

        let key = PaymentKey {
            debtor: switch_domain::ParticipantId::new(&existing.debtor)
                .map_err(ClearingError::from)?,
            end_to_end_id: switch_domain::EndToEndId(existing.end_to_end_id.clone()),
        };

        let (new_status, returned_payment) = if accepted {
            let payment = load_payment(&mut tx, &key, true)
                .await?
                .ok_or(ClearingError::UnknownPayment)?;
            let returned = return_payment_in_tx(
                &mut tx,
                &key,
                payment.instruction.amount,
                existing.reason_code.as_deref().or(resolution_code),
            )
            .await?;
            (RecallStatus::Accepted, Some(returned))
        } else {
            (RecallStatus::Rejected, None)
        };

        sqlx::query(
            "UPDATE payment_recalls
             SET status = $2,
                 resolution_code = $3,
                 resolved_at = CURRENT_TIMESTAMP
             WHERE case_id = $1",
        )
        .bind(case_id)
        .bind(new_status.as_str())
        .bind(resolution_code)
        .execute(&mut *tx)
        .await?;

        let updated = load_recall_tx(&mut tx, case_id, false)
            .await?
            .ok_or(StorageError::InvalidPayment)?;
        tx.commit().await?;
        Ok((updated, returned_payment))
    }
}

async fn load_recall_tx(
    conn: &mut sqlx::PgConnection,
    case_id: &str,
    for_update: bool,
) -> Result<Option<RecallRecord>, StorageError> {
    let sql = if for_update {
        "SELECT case_id, debtor, end_to_end_id, status, reason_code, resolution_code
         FROM payment_recalls
         WHERE case_id = $1
         FOR UPDATE"
    } else {
        "SELECT case_id, debtor, end_to_end_id, status, reason_code, resolution_code
         FROM payment_recalls
         WHERE case_id = $1"
    };
    let Some(row) = sqlx::query(sql).bind(case_id).fetch_optional(conn).await? else {
        return Ok(None);
    };
    let status_raw: String = row.try_get("status")?;
    Ok(Some(RecallRecord {
        case_id: row.try_get("case_id")?,
        debtor: row.try_get("debtor")?,
        end_to_end_id: row.try_get("end_to_end_id")?,
        status: RecallStatus::from_str(&status_raw)?,
        reason_code: row.try_get("reason_code")?,
        resolution_code: row.try_get("resolution_code")?,
    }))
}
