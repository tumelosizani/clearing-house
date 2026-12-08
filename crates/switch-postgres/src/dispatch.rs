use std::num::NonZeroU16;

use iso20022_codec::MessageFormat;
use sqlx::{PgPool, Postgres, Transaction};
use switch_domain::{
    ClearingError, EndToEndId, ParticipantId, Payment, PaymentKey, SettlementState,
};

use crate::StorageError;

pub struct DispatchRequest<'a> {
    pub message_id: &'a str,
    pub format: MessageFormat,
    pub payload: &'a str,
    pub port: Option<NonZeroU16>,
    pub endpoint_url: Option<&'a str>,
}

#[derive(sqlx::FromRow)]
pub struct DispatchJob {
    pub id: i64,
    pub debtor: String,
    pub end_to_end_id: String,
    pub creditor: String,
    pub message_id: String,
    pub content_type: String,
    pub payload: String,
    pub port: Option<i32>,
    pub endpoint_url: Option<String>,
    pub remaining_ms: i64,
}

impl DispatchJob {
    pub fn payment_key(&self) -> Result<PaymentKey, ClearingError> {
        Ok(PaymentKey {
            debtor: ParticipantId::new(self.debtor.clone())?,
            end_to_end_id: EndToEndId(self.end_to_end_id.clone()),
        })
    }
}

#[derive(Debug, Clone)]
pub struct DispatchQueue {
    pool: PgPool,
}

impl DispatchQueue {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn claim_dispatch(&self) -> Result<Option<DispatchJob>, StorageError> {
        // The claim expires after one second so another process can recover it.
        // Keep the lease longer than the worker's HTTP attempt budget.
        let job = sqlx::query_as(
            "WITH due AS (
                SELECT id FROM creditor_dispatch_jobs
                WHERE next_attempt_at <= clock_timestamp()
                ORDER BY next_attempt_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
             )
             UPDATE creditor_dispatch_jobs AS job
             SET next_attempt_at = CASE
                 WHEN job.deadline_at <= clock_timestamp() THEN clock_timestamp() + interval '1 second'
                 ELSE LEAST(job.deadline_at, clock_timestamp() + interval '1 second')
             END
             FROM due, clearing_payments AS payment
             WHERE job.id = due.id AND payment.debtor = job.debtor
               AND payment.end_to_end_id = job.end_to_end_id
             RETURNING job.id, job.debtor, job.end_to_end_id, payment.creditor, job.message_id,
                       job.content_type, job.payload, job.port, job.endpoint_url,
                       ceil(extract(epoch FROM (job.deadline_at - clock_timestamp())) * 1000)::bigint
                           AS remaining_ms",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(job)
    }
}

pub(crate) async fn enqueue_tx(
    tx: &mut Transaction<'_, Postgres>,
    payment: &Payment,
    dispatch: Option<DispatchRequest<'_>>,
) -> Result<(), sqlx::Error> {
    let Some(dispatch) = dispatch.filter(|d| {
        payment.state == SettlementState::Reserved && (d.endpoint_url.is_some() || d.port.is_some())
    }) else {
        return Ok(());
    };
    let key = &payment.instruction.key;
    sqlx::query(
        "INSERT INTO creditor_dispatch_jobs
         (debtor, end_to_end_id, message_id, content_type, payload, port, endpoint_url, deadline_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, clock_timestamp() + interval '3 seconds')
         ON CONFLICT (debtor, end_to_end_id) DO NOTHING",
    )
    .bind(key.debtor.as_str())
    .bind(&key.end_to_end_id.0)
    .bind(dispatch.message_id)
    .bind(dispatch.format.content_type())
    .bind(dispatch.payload)
    .bind(dispatch.port.map(|p| i32::from(p.get())))
    .bind(dispatch.endpoint_url)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
