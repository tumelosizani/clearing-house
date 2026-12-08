use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use switch_domain::{
    Balance, ClearingError, Currency, ParticipantId, Payment, PaymentInstruction, PaymentKey,
    Rejection, SettlementState, SwitchError,
};

use crate::{
    StorageError,
    dispatch::{DispatchRequest, enqueue_tx},
};

#[derive(Debug, Clone)]
pub struct ClearingStore {
    pool: PgPool,
}

impl ClearingStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn open_position(
        &self,
        participant: &ParticipantId,
        currency: &Currency,
        available: Decimal,
    ) -> Result<(), StorageError> {
        if available < Decimal::ZERO {
            return Err(ClearingError::InvalidAmount.into());
        }
        let inserted = sqlx::query(
            "INSERT INTO clearing_positions (participant, currency, available)
             VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(participant.as_str())
        .bind(&currency.0)
        .bind(available)
        .execute(&self.pool)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(ClearingError::DuplicatePosition.into());
        }
        Ok(())
    }

    pub async fn credit_position(
        &self,
        participant: &ParticipantId,
        currency: &Currency,
        amount: Decimal,
    ) -> Result<Balance, StorageError> {
        self.adjust_position(participant, currency, amount, true)
            .await
    }

    pub async fn debit_position(
        &self,
        participant: &ParticipantId,
        currency: &Currency,
        amount: Decimal,
    ) -> Result<Balance, StorageError> {
        self.adjust_position(participant, currency, amount, false)
            .await
    }

    async fn adjust_position(
        &self,
        participant: &ParticipantId,
        currency: &Currency,
        amount: Decimal,
        is_credit: bool,
    ) -> Result<Balance, StorageError> {
        if amount <= Decimal::ZERO {
            return Err(ClearingError::InvalidAmount.into());
        }
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query_as::<_, (Decimal, Decimal)>(
            "SELECT available, reserved FROM clearing_positions
             WHERE participant = $1 AND currency = $2
             FOR NO KEY UPDATE",
        )
        .bind(participant.as_str())
        .bind(&currency.0)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ClearingError::UnknownPosition)?;

        let balance = Balance {
            available: row.0,
            reserved: row.1,
        };
        let updated = if is_credit {
            balance.credit(amount)?
        } else {
            balance.debit(amount)?
        };
        write_balance(&mut tx, participant, currency, updated).await?;
        tx.commit().await?;
        Ok(updated)
    }

    pub async fn balance(
        &self,
        participant: &ParticipantId,
        currency: &Currency,
    ) -> Result<Option<Balance>, StorageError> {
        let row = sqlx::query_as::<_, (Decimal, Decimal)>(
            "SELECT available, reserved FROM clearing_positions WHERE participant = $1 AND currency = $2",
        )
        .bind(participant.as_str())
        .bind(&currency.0)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(available, reserved)| Balance {
            available,
            reserved,
        }))
    }

    pub async fn payment(&self, key: &PaymentKey) -> Result<Option<Payment>, StorageError> {
        let mut connection = self.pool.acquire().await?;
        load_payment(&mut connection, key, false).await
    }

    /// Returns the current committed outcome for an identical submission.
    pub async fn submit(&self, instruction: PaymentInstruction) -> Result<Payment, StorageError> {
        self.submit_with_dispatch(instruction, None).await
    }

    pub async fn submit_with_dispatch(
        &self,
        instruction: PaymentInstruction,
        dispatch: Option<DispatchRequest<'_>>,
    ) -> Result<Payment, StorageError> {
        let settlement_debtor = instruction.key.debtor.clone();
        let settlement_creditor = instruction.creditor.clone();
        self.submit_with_settlement_and_dispatch(
            instruction,
            settlement_debtor,
            settlement_creditor,
            dispatch,
        )
        .await
    }

    pub async fn submit_with_settlement_and_dispatch(
        &self,
        instruction: PaymentInstruction,
        settlement_debtor: ParticipantId,
        settlement_creditor: ParticipantId,
        dispatch: Option<DispatchRequest<'_>>,
    ) -> Result<Payment, StorageError> {
        let mut tx = self.pool.begin().await?;
        if let Some(payment) = load_payment(&mut tx, &instruction.key, true).await? {
            return replay_and_enqueue(tx, payment, &instruction, dispatch).await;
        }
        instruction.validate()?;
        let key = &instruction.key;
        let inserted = sqlx::query(
            "INSERT INTO clearing_payments (
                debtor, end_to_end_id, creditor, settlement_debtor, settlement_creditor,
                currency, amount, state
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending')
             ON CONFLICT (debtor, end_to_end_id) DO NOTHING",
        )
        .bind(key.debtor.as_str())
        .bind(&key.end_to_end_id.0)
        .bind(instruction.creditor.as_str())
        .bind(settlement_debtor.as_str())
        .bind(settlement_creditor.as_str())
        .bind(&instruction.currency.0)
        .bind(instruction.amount)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            let payment = load_payment(&mut tx, key, true)
                .await?
                .ok_or(StorageError::InvalidPayment)?;
            return replay_and_enqueue(tx, payment, &instruction, dispatch).await;
        }

        let (debtor, _) = lock_positions(
            &mut tx,
            &settlement_debtor,
            &settlement_creditor,
            &instruction.currency,
        )
        .await?;
        let (state, rejection) = match debtor.reserve(instruction.amount) {
            Ok(balance) => {
                write_balance(&mut tx, &settlement_debtor, &instruction.currency, balance).await?;
                post(
                    &mut tx,
                    &instruction,
                    &settlement_debtor,
                    &settlement_creditor,
                    Movement::Reserve,
                )
                .await?;
                ("reserved", None)
            }
            Err(ClearingError::Scheme(SwitchError::InsufficientLiquidity)) => {
                ("rejected", Some("liquidity"))
            }
            Err(error) => return Err(error.into()),
        };
        let payment = write_payment_update(&mut tx, key, state, rejection, None).await?;
        enqueue_tx(&mut tx, &payment, dispatch).await?;
        tx.commit().await?;
        Ok(payment)
    }

    pub async fn accept(&self, key: &PaymentKey) -> Result<Payment, StorageError> {
        self.finish(key, None).await
    }

    pub async fn reject(&self, key: &PaymentKey) -> Result<Payment, StorageError> {
        self.finish(key, Some("creditor")).await
    }

    pub async fn timeout(&self, key: &PaymentKey) -> Result<Payment, StorageError> {
        self.finish(key, Some("timeout")).await
    }

    pub async fn settle_fi_transfer(
        &self,
        instruction: PaymentInstruction,
        settlement_debtor: ParticipantId,
        settlement_creditor: ParticipantId,
    ) -> Result<Payment, StorageError> {
        let mut tx = self.pool.begin().await?;
        if let Some(payment) = load_payment(&mut tx, &instruction.key, true).await? {
            let payment = replay(payment, &instruction)?;
            tx.commit().await?;
            return Ok(payment);
        }
        instruction.validate()?;
        let key = &instruction.key;
        let inserted = sqlx::query(
            "INSERT INTO clearing_payments (
                debtor, end_to_end_id, creditor, settlement_debtor, settlement_creditor,
                currency, amount, state
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending')
             ON CONFLICT (debtor, end_to_end_id) DO NOTHING",
        )
        .bind(key.debtor.as_str())
        .bind(&key.end_to_end_id.0)
        .bind(instruction.creditor.as_str())
        .bind(settlement_debtor.as_str())
        .bind(settlement_creditor.as_str())
        .bind(&instruction.currency.0)
        .bind(instruction.amount)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            let payment = load_payment(&mut tx, key, true)
                .await?
                .ok_or(StorageError::InvalidPayment)?;
            let payment = replay(payment, &instruction)?;
            tx.commit().await?;
            return Ok(payment);
        }

        let (debtor, creditor) = lock_positions(
            &mut tx,
            &settlement_debtor,
            &settlement_creditor,
            &instruction.currency,
        )
        .await?;
        let (state, rejection) = match debtor.debit(instruction.amount) {
            Ok(debited) => {
                if settlement_debtor == settlement_creditor {
                    let updated = debited.credit(instruction.amount)?;
                    write_balance(&mut tx, &settlement_debtor, &instruction.currency, updated)
                        .await?;
                } else {
                    let credited = creditor.credit(instruction.amount)?;
                    write_balance(&mut tx, &settlement_debtor, &instruction.currency, debited)
                        .await?;
                    write_balance(
                        &mut tx,
                        &settlement_creditor,
                        &instruction.currency,
                        credited,
                    )
                    .await?;
                }
                post(
                    &mut tx,
                    &instruction,
                    &settlement_debtor,
                    &settlement_creditor,
                    Movement::Settle,
                )
                .await?;
                ("settled", None)
            }
            Err(ClearingError::Scheme(SwitchError::InsufficientLiquidity)) => {
                ("rejected", Some("liquidity"))
            }
            Err(error) => return Err(error.into()),
        };
        let payment = write_payment_update(&mut tx, key, state, rejection, None).await?;
        tx.commit().await?;
        Ok(payment)
    }

    pub async fn return_payment(
        &self,
        key: &PaymentKey,
        amount: Decimal,
        reason: Option<&str>,
    ) -> Result<Payment, StorageError> {
        let mut tx = self.pool.begin().await?;
        let payment = return_payment_in_tx(&mut tx, key, amount, reason).await?;
        tx.commit().await?;
        Ok(payment)
    }

    async fn finish(
        &self,
        key: &PaymentKey,
        rejection: Option<&str>,
    ) -> Result<Payment, StorageError> {
        let mut tx = self.pool.begin().await?;
        let payment = load_payment(&mut tx, key, true)
            .await?
            .ok_or(ClearingError::UnknownPayment)?;
        if payment.state != SettlementState::Reserved {
            return Err(ClearingError::InvalidState(payment.state).into());
        }

        let instruction = &payment.instruction;
        let settlement_debtor = &payment.settlement_debtor;
        let settlement_creditor = &payment.settlement_creditor;
        let (debtor, creditor) = lock_positions(
            &mut tx,
            settlement_debtor,
            settlement_creditor,
            &instruction.currency,
        )
        .await?;
        let expired = sqlx::query_scalar::<_, bool>(
            "SELECT deadline_at <= clock_timestamp() FROM creditor_dispatch_jobs
             WHERE debtor = $1 AND end_to_end_id = $2",
        )
        .bind(key.debtor.as_str())
        .bind(&key.end_to_end_id.0)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or(false);
        let rejection = if expired { Some("timeout") } else { rejection };
        let amount = instruction.amount;
        let currency = &instruction.currency;
        let debtor = debtor.consume(amount)?;
        let (state, movement) = if rejection.is_some() {
            write_balance(&mut tx, settlement_debtor, currency, debtor.credit(amount)?).await?;
            ("rejected", Movement::Release)
        } else if settlement_debtor == settlement_creditor {
            write_balance(&mut tx, settlement_debtor, currency, debtor.credit(amount)?).await?;
            ("settled", Movement::Settle)
        } else {
            let creditor = creditor.credit(amount)?;
            write_balance(&mut tx, settlement_debtor, currency, debtor).await?;
            write_balance(&mut tx, settlement_creditor, currency, creditor).await?;
            ("settled", Movement::Settle)
        };
        post(
            &mut tx,
            instruction,
            settlement_debtor,
            settlement_creditor,
            movement,
        )
        .await?;
        let payment = write_payment_update(&mut tx, key, state, rejection, None).await?;
        sqlx::query("DELETE FROM creditor_dispatch_jobs WHERE debtor = $1 AND end_to_end_id = $2")
            .bind(key.debtor.as_str())
            .bind(&key.end_to_end_id.0)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(payment)
    }
}

async fn replay_and_enqueue(
    mut tx: Transaction<'_, Postgres>,
    payment: Payment,
    instruction: &PaymentInstruction,
    dispatch: Option<DispatchRequest<'_>>,
) -> Result<Payment, StorageError> {
    let payment = replay(payment, instruction)?;
    enqueue_tx(&mut tx, &payment, dispatch).await?;
    tx.commit().await?;
    Ok(payment)
}

fn replay(payment: Payment, instruction: &PaymentInstruction) -> Result<Payment, StorageError> {
    if &payment.instruction != instruction {
        return Err(ClearingError::from(SwitchError::DuplicateTransaction(
            instruction.key.end_to_end_id.0.clone(),
        ))
        .into());
    }
    Ok(payment)
}

type PaymentRow = (
    String,
    String,
    String,
    String,
    Decimal,
    String,
    Option<String>,
    Option<String>,
);

fn decode_payment(key: &PaymentKey, row: PaymentRow) -> Result<Payment, StorageError> {
    let (
        creditor,
        settlement_debtor,
        settlement_creditor,
        currency,
        amount,
        state,
        rejection,
        return_reason,
    ) = row;
    let (state, rejection) = match (state.as_str(), rejection.as_deref()) {
        ("reserved", None) => (SettlementState::Reserved, None),
        ("settled", None) => (SettlementState::Settled, None),
        ("returned", None) => (SettlementState::Returned, None),
        ("rejected", Some("creditor")) => {
            (SettlementState::Rejected, Some(Rejection::CreditorRejected))
        }
        ("rejected", Some("timeout")) => (SettlementState::Rejected, Some(Rejection::Timeout)),
        ("rejected", Some("liquidity")) => (
            SettlementState::Rejected,
            Some(Rejection::InsufficientLiquidity),
        ),
        _ => return Err(StorageError::InvalidPayment),
    };
    Ok(Payment {
        instruction: PaymentInstruction {
            key: key.clone(),
            creditor: ParticipantId::new(creditor).map_err(ClearingError::from)?,
            currency: Currency(currency),
            amount,
        },
        settlement_debtor: ParticipantId::new(settlement_debtor).map_err(ClearingError::from)?,
        settlement_creditor: ParticipantId::new(settlement_creditor)
            .map_err(ClearingError::from)?,
        state,
        rejection,
        return_reason,
    })
}

pub(crate) async fn return_payment_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    key: &PaymentKey,
    amount: Decimal,
    reason: Option<&str>,
) -> Result<Payment, StorageError> {
    let payment = load_payment(tx, key, true)
        .await?
        .ok_or(ClearingError::UnknownPayment)?;
    if payment.state == SettlementState::Returned && payment.instruction.amount == amount {
        return Ok(payment);
    }
    if payment.state != SettlementState::Settled {
        return Err(ClearingError::InvalidState(payment.state).into());
    }
    let instruction = &payment.instruction;
    if amount <= Decimal::ZERO || amount != instruction.amount {
        return Err(ClearingError::InvalidAmount.into());
    }

    let settlement_debtor = &payment.settlement_debtor;
    let settlement_creditor = &payment.settlement_creditor;
    let (debtor, creditor) = lock_positions(
        tx,
        settlement_debtor,
        settlement_creditor,
        &instruction.currency,
    )
    .await?;
    let currency = &instruction.currency;
    if settlement_debtor == settlement_creditor {
        let restored = creditor.debit(amount)?.credit(amount)?;
        write_balance(tx, settlement_debtor, currency, restored).await?;
    } else {
        let creditor = creditor.debit(amount)?;
        let debtor = debtor.credit(amount)?;
        write_balance(tx, settlement_creditor, currency, creditor).await?;
        write_balance(tx, settlement_debtor, currency, debtor).await?;
    }
    post(
        tx,
        instruction,
        settlement_debtor,
        settlement_creditor,
        Movement::Return,
    )
    .await?;
    write_payment_update(tx, key, "returned", None, reason).await
}

pub(crate) async fn load_payment(
    connection: &mut sqlx::PgConnection,
    key: &PaymentKey,
    lock: bool,
) -> Result<Option<Payment>, StorageError> {
    let mut sql = String::from(
        "SELECT creditor, settlement_debtor, settlement_creditor, currency, amount, state, rejection, return_reason
         FROM clearing_payments
         WHERE debtor = $1 AND end_to_end_id = $2",
    );
    if lock {
        sql.push_str(" FOR NO KEY UPDATE");
    }
    let row = sqlx::query_as::<_, PaymentRow>(&sql)
        .bind(key.debtor.as_str())
        .bind(&key.end_to_end_id.0)
        .fetch_optional(connection)
        .await?;
    row.map(|row| decode_payment(key, row)).transpose()
}

async fn write_payment_update(
    tx: &mut Transaction<'_, Postgres>,
    key: &PaymentKey,
    state: &str,
    rejection: Option<&str>,
    return_reason: Option<&str>,
) -> Result<Payment, StorageError> {
    let row = sqlx::query_as::<_, PaymentRow>(
        "UPDATE clearing_payments
         SET state = $3, rejection = $4, return_reason = COALESCE($5, return_reason)
         WHERE debtor = $1 AND end_to_end_id = $2
         RETURNING creditor, settlement_debtor, settlement_creditor, currency, amount, state, rejection, return_reason",
    )
    .bind(key.debtor.as_str())
    .bind(&key.end_to_end_id.0)
    .bind(state)
    .bind(rejection)
    .bind(return_reason)
    .fetch_one(&mut **tx)
    .await?;
    decode_payment(key, row)
}

async fn lock_positions(
    tx: &mut Transaction<'_, Postgres>,
    settlement_debtor: &ParticipantId,
    settlement_creditor: &ParticipantId,
    currency: &Currency,
) -> Result<(Balance, Balance), StorageError> {
    let debtor = settlement_debtor.as_str();
    let creditor = settlement_creditor.as_str();
    // Lock in database key order, including when two payments run in opposite directions.
    let rows = sqlx::query_as::<_, (String, Decimal, Decimal)>(
        "SELECT participant, available, reserved FROM clearing_positions
         WHERE currency = $1 AND participant IN ($2, $3)
         ORDER BY participant FOR NO KEY UPDATE",
    )
    .bind(&currency.0)
    .bind(debtor)
    .bind(creditor)
    .fetch_all(&mut **tx)
    .await?;
    if debtor == creditor {
        let [only] = rows.as_slice() else {
            return Err(ClearingError::UnknownPosition.into());
        };
        let bal = Balance {
            available: only.1,
            reserved: only.2,
        };
        return Ok((bal, bal));
    }
    let [first, second] = rows.as_slice() else {
        return Err(ClearingError::UnknownPosition.into());
    };
    let (debit, credit) = if first.0 == debtor {
        (first, second)
    } else {
        (second, first)
    };
    Ok((
        Balance {
            available: debit.1,
            reserved: debit.2,
        },
        Balance {
            available: credit.1,
            reserved: credit.2,
        },
    ))
}

pub(crate) async fn write_balance(
    tx: &mut Transaction<'_, Postgres>,
    participant: &ParticipantId,
    currency: &Currency,
    balance: Balance,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE clearing_positions SET available = $3, reserved = $4
         WHERE participant = $1 AND currency = $2",
    )
    .bind(participant.as_str())
    .bind(&currency.0)
    .bind(balance.available)
    .bind(balance.reserved)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

enum Movement {
    Reserve,
    Settle,
    Release,
    Return,
}

async fn post(
    tx: &mut Transaction<'_, Postgres>,
    instruction: &PaymentInstruction,
    settlement_debtor: &ParticipantId,
    settlement_creditor: &ParticipantId,
    movement: Movement,
) -> Result<(), sqlx::Error> {
    let debtor = instruction.key.debtor.as_str();
    let s_debtor = settlement_debtor.as_str();
    let s_creditor = settlement_creditor.as_str();
    let (phase, from_participant, from_bucket, to_participant, to_bucket) = match movement {
        Movement::Reserve => ("reservation", s_debtor, "available", s_debtor, "reserved"),
        Movement::Settle => (
            "finalization",
            s_debtor,
            "reserved",
            s_creditor,
            "available",
        ),
        Movement::Release => ("finalization", s_debtor, "reserved", s_debtor, "available"),
        Movement::Return => ("return", s_creditor, "available", s_debtor, "available"),
    };
    sqlx::query(
        "INSERT INTO clearing_journal
         (debtor, end_to_end_id, currency, phase, from_participant, from_bucket, to_participant, to_bucket, amount)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(debtor)
    .bind(&instruction.key.end_to_end_id.0)
    .bind(&instruction.currency.0)
    .bind(phase)
    .bind(from_participant)
    .bind(from_bucket)
    .bind(to_participant)
    .bind(to_bucket)
    .bind(instruction.amount)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
