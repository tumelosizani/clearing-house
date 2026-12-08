use std::num::NonZeroU16;

use iso20022_codec::MessageFormat;
use rust_decimal::Decimal;
use sqlx::{PgPool, postgres::PgPoolOptions};
use switch_domain::{
    Balance, ClearingError, Currency, EndToEndId, ParticipantId, PaymentInstruction, PaymentKey,
    Rejection, SettlementState, SwitchError,
};

use super::*;

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn dispatch_claim_survives_reconnect_and_expired_acceptance_releases_funds(pool: PgPool) {
    let options = pool.connect_options();
    let store = ClearingStore::from_pool(pool.clone());
    let queue = DispatchQueue::from_pool(pool.clone());
    let payment = prefund(&store, 20).await;
    let dispatch = || DispatchRequest {
        message_id: "MSG-1",
        format: MessageFormat::Xml,
        payload: "<Document/>",
        port: Some(NonZeroU16::new(8081).unwrap()),
        endpoint_url: None,
    };
    let reserved = store
        .submit_with_dispatch(payment.clone(), Some(dispatch()))
        .await
        .unwrap();
    assert_eq!(reserved.state, SettlementState::Reserved);
    let first = queue.claim_dispatch().await.unwrap().unwrap();
    assert!(queue.claim_dispatch().await.unwrap().is_none());
    assert_eq!(
        store
            .submit_with_dispatch(payment.clone(), Some(dispatch()))
            .await
            .unwrap(),
        reserved
    );
    pool.close().await;

    let pool = PgPoolOptions::new()
        .connect_with((*options).clone())
        .await
        .unwrap();
    let store = ClearingStore::from_pool(pool.clone());
    let queue = DispatchQueue::from_pool(pool.clone());
    sqlx::query("UPDATE creditor_dispatch_jobs SET next_attempt_at = clock_timestamp() - interval '1 second', deadline_at = clock_timestamp() - interval '1 second'")
        .execute(&pool).await.unwrap();
    let recovered = queue.claim_dispatch().await.unwrap().unwrap();
    assert_eq!(first.id, recovered.id);
    assert_eq!(first.payload, recovered.payload);
    assert!(recovered.remaining_ms <= 0);

    let result = store.accept(&payment.key).await.unwrap();
    assert_eq!(result.rejection, Some(Rejection::Timeout));
    assert!(store.accept(&payment.key).await.is_err());
    assert!(queue.claim_dispatch().await.unwrap().is_none());
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        Balance {
            available: 100.into(),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(
        balance(&store, &payment.creditor, &payment).await.available,
        20.into()
    );
    assert_eq!(posting_totals(&pool).await, (4, Decimal::ZERO));
}

async fn prefund(store: &ClearingStore, creditor_balance: i64) -> PaymentInstruction {
    let debtor = ParticipantId::new("BANKUS33").unwrap();
    let creditor = ParticipantId::new("BANKGB2L").unwrap();
    let currency = Currency("USD".into());
    store
        .open_position(&debtor, &currency, 100.into())
        .await
        .unwrap();
    store
        .open_position(&creditor, &currency, creditor_balance.into())
        .await
        .unwrap();
    PaymentInstruction {
        key: PaymentKey {
            debtor,
            end_to_end_id: EndToEndId("PAY-1".into()),
        },
        creditor,
        currency,
        amount: Decimal::new(3025, 2),
    }
}

async fn balance(
    store: &ClearingStore,
    participant: &ParticipantId,
    payment: &PaymentInstruction,
) -> Balance {
    store
        .balance(participant, &payment.currency)
        .await
        .unwrap()
        .unwrap()
}

async fn posting_totals(pool: &PgPool) -> (i64, Decimal) {
    sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(delta), 0) FROM clearing_postings")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn concurrent_retries_reserve_once_and_replay_after_reconnect(pool: PgPool) {
    let connect_options = pool.connect_options();
    let store = ClearingStore::from_pool(pool.clone());
    let payment = prefund(&store, 20).await;
    let (first, retry) = tokio::join!(store.submit(payment.clone()), store.submit(payment.clone()));
    let reserved = first.unwrap();
    assert_eq!(reserved.state, SettlementState::Reserved);
    assert_eq!(retry.unwrap(), reserved);
    assert_eq!(posting_totals(&pool).await, (2, Decimal::ZERO));
    pool.close().await;

    let pool = PgPoolOptions::new()
        .connect_with((*connect_options).clone())
        .await
        .unwrap();
    let store = ClearingStore::from_pool(pool.clone());
    assert_eq!(store.submit(payment.clone()).await.unwrap(), reserved);
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment)
            .await
            .reserved,
        payment.amount
    );

    let mut conflicting = payment.clone();
    conflicting.amount += Decimal::ONE;
    assert!(matches!(
        store.submit(conflicting).await,
        Err(StorageError::Clearing(ClearingError::Scheme(
            SwitchError::DuplicateTransaction(_)
        )))
    ));
    let settled = store.accept(&payment.key).await.unwrap();
    assert_eq!(settled.state, SettlementState::Settled);
    assert_eq!(store.submit(payment.clone()).await.unwrap(), settled);
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        Balance {
            available: Decimal::new(6975, 2),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(
        balance(&store, &payment.creditor, &payment).await.available,
        Decimal::new(5025, 2)
    );
    assert_eq!(posting_totals(&pool).await, (4, Decimal::ZERO));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn failed_journal_write_rolls_back_settlement_and_allows_release(pool: PgPool) {
    let store = ClearingStore::from_pool(pool.clone());
    let payment = prefund(&store, 20).await;
    let reserved = store.submit(payment.clone()).await.unwrap();
    let debtor_before = balance(&store, &payment.key.debtor, &payment).await;
    let creditor_before = balance(&store, &payment.creditor, &payment).await;
    sqlx::query("ALTER TABLE clearing_journal ADD CONSTRAINT fail_finalization CHECK (phase <> 'finalization')")
        .execute(&pool).await.unwrap();

    assert!(matches!(
        store.accept(&payment.key).await,
        Err(StorageError::Database(_))
    ));
    assert_eq!(store.payment(&payment.key).await.unwrap(), Some(reserved));
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        debtor_before
    );
    assert_eq!(
        balance(&store, &payment.creditor, &payment).await,
        creditor_before
    );
    assert_eq!(posting_totals(&pool).await, (2, Decimal::ZERO));

    sqlx::query("ALTER TABLE clearing_journal DROP CONSTRAINT fail_finalization")
        .execute(&pool)
        .await
        .unwrap();
    let expired = store.timeout(&payment.key).await.unwrap();
    assert_eq!(expired.rejection.unwrap().iso_reason_code(), Some("AB05"));
    assert!(store.accept(&payment.key).await.is_err());
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        Balance {
            available: 100.into(),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(
        balance(&store, &payment.creditor, &payment).await,
        creditor_before
    );
    assert_eq!(posting_totals(&pool).await, (4, Decimal::ZERO));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn insufficient_liquidity_is_replayed_without_postings(pool: PgPool) {
    let store = ClearingStore::from_pool(pool.clone());
    let mut payment = prefund(&store, 20).await;
    payment.amount = 101.into();
    let rejected = store.submit(payment.clone()).await.unwrap();
    assert_eq!(rejected.state, SettlementState::Rejected);
    assert_eq!(rejected.rejection.unwrap().iso_reason_code(), Some("AM04"));
    assert_eq!(store.submit(payment.clone()).await.unwrap(), rejected);
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        Balance {
            available: 100.into(),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(posting_totals(&pool).await, (0, Decimal::ZERO));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn return_payment_reverses_settled_funds_and_is_idempotent(pool: PgPool) {
    let store = ClearingStore::from_pool(pool.clone());
    let payment = prefund(&store, 20).await;
    store.submit(payment.clone()).await.unwrap();
    store.accept(&payment.key).await.unwrap();

    let returned = store
        .return_payment(&payment.key, payment.amount, Some("AC04"))
        .await
        .unwrap();
    assert_eq!(returned.state, SettlementState::Returned);
    assert_eq!(returned.return_reason.as_deref(), Some("AC04"));
    assert_eq!(
        store
            .return_payment(&payment.key, payment.amount, Some("AC04"))
            .await
            .unwrap(),
        returned
    );
    assert_eq!(
        balance(&store, &payment.key.debtor, &payment).await,
        Balance {
            available: 100.into(),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(
        balance(&store, &payment.creditor, &payment).await,
        Balance {
            available: 20.into(),
            reserved: Decimal::ZERO
        }
    );
    assert_eq!(posting_totals(&pool).await, (6, Decimal::ZERO));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn message_archive_records_json_and_xml_metadata_idempotently(pool: PgPool) {
    let store = ArchiveStore::from_pool(pool);
    let record = MessageArchiveRecord {
        debtor: "BANKUS33".to_string(),
        end_to_end_id: "E2E-ARCHIVE-001".to_string(),
        message_id: "MSG-ARCHIVE-001".to_string(),
        message_type: "pacs.008".to_string(),
        inbound_format: "json".to_string(),
        payload_json: Some(
            serde_json::json!({"groupHeader": {"messageIdentification": "MSG-ARCHIVE-001"}}),
        ),
        xml_blob_uri: Some(
            "s3://clearing-archive/pacs.008/BANKUS33/E2E-ARCHIVE-001.xml".to_string(),
        ),
        xml_sha256: Some(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
        ),
    };

    store.record_message(&record).await.unwrap();
    // Duplicate key should be a no-op and preserve the original record.
    let mut duplicate = record.clone();
    duplicate.xml_sha256 = Some("different".to_string());
    store.record_message(&duplicate).await.unwrap();

    let fetched = store
        .get_message("BANKUS33", "E2E-ARCHIVE-001", "pacs.008")
        .await
        .unwrap()
        .expect("archived message should exist");
    assert_eq!(fetched, record);
}
