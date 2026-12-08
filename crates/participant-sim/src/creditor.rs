use std::sync::{Arc, atomic::AtomicU64};
use std::time::Duration;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use clap::ValueEnum;
use iso20022_codec::{MessageFormat, encode, pacs002};

use crate::chaos::next_unit_f64;

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Outcome {
    Accept,
    Reject,
    Timeout,
}

#[derive(Clone)]
pub(crate) struct Creditor {
    pub(crate) bic: String,
    pub(crate) outcome: Outcome,
    pub(crate) chaos_reject_rate: f64,
    pub(crate) chaos_timeout_rate: f64,
    pub(crate) chaos_latency_ms: u64,
    pub(crate) rng_state: Arc<AtomicU64>,
}

pub(crate) async fn serve(port: u16, creditor: Creditor) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    tracing::info!(address = %listener.local_addr()?, bic = %creditor.bic, "creditor simulator listening");
    let app = Router::new()
        .route("/v1/pacs008", post(receive_payment))
        .with_state(creditor);
    axum::serve(listener, app).await?;
    Ok(())
}

async fn receive_payment(
    State(creditor): State<Creditor>,
    headers: HeaderMap,
    body: String,
) -> Result<impl IntoResponse, StatusCode> {
    if creditor.chaos_latency_ms > 0 {
        tokio::time::sleep(Duration::from_millis(creditor.chaos_latency_ms)).await;
    }
    let format = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| MessageFormat::from_media_type(value).ok())
        .ok_or(StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
    let document =
        iso20022_codec::decode_pacs008_any(&body, format).map_err(|_| StatusCode::BAD_REQUEST)?;
    if document.transaction_count() != 1 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let version = document.version();
    let msg_id = document.group_header().msg_id.clone();
    let payment = document
        .first_transaction()
        .ok_or(StatusCode::BAD_REQUEST)?;
    if payment.cdtr_agt.fin_instn_id.bicfi.as_deref() != Some(creditor.bic.as_str()) {
        return Err(StatusCode::NOT_FOUND);
    }

    let roll = next_unit_f64(&creditor.rng_state);
    let outcome = if creditor.chaos_timeout_rate > 0.0 && roll < creditor.chaos_timeout_rate {
        Outcome::Timeout
    } else if creditor.chaos_reject_rate > 0.0
        && roll < creditor.chaos_timeout_rate + creditor.chaos_reject_rate
    {
        Outcome::Reject
    } else {
        creditor.outcome
    };

    let status = match outcome {
        Outcome::Accept => pacs002::Decision::Accept,
        Outcome::Reject => pacs002::Decision::Reject,
        Outcome::Timeout => return std::future::pending().await,
    };
    let document = pacs002::Document {
        namespace: pacs002::NAMESPACE.into(),
        report: pacs002::StatusReport {
            header: pacs002::GroupHeader {
                message_id: msg_id.clone(),
                created_at: chrono::Utc::now().to_rfc3339(),
                creditor: payment.cdtr_agt.clone(),
            },
            transactions: vec![pacs002::TransactionStatus {
                original_group: pacs002::OriginalGroup {
                    message_id: msg_id,
                    message_name: version.message_name().into(),
                },
                end_to_end_id: payment.pmt_id.end_to_end_id.clone(),
                status,
            }],
        },
    };
    let payload =
        encode(&document, MessageFormat::Xml).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(([(header::CONTENT_TYPE, "application/xml")], payload))
}
