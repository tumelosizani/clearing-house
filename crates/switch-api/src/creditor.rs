use std::str::from_utf8;
use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};
use iso20022_codec::{
    CodecError, MessageFormat, decode, decode_camt029, decode_pacs008_any, pacs002,
};
use switch_domain::ClearingError;
use switch_postgres::{
    ClearingStore, DispatchJob, DispatchQueue, RecallDispatchJob, RecallStore, StorageError,
};
use thiserror::Error;
use tokio::{
    task::JoinSet,
    time::{interval, timeout},
};

#[derive(Debug, Error)]
enum DispatchError {
    #[error("codec error: {0}")]
    Codec(#[from] CodecError),
    #[error("failed to build creditor request: {0}")]
    RequestBuild(#[from] axum::http::Error),
    #[error("HTTP request failed: {0}")]
    Http(#[from] hyper_util::client::legacy::Error),
    #[error("creditor returned non-success status {0}")]
    HttpStatus(StatusCode),
    #[error("creditor response missing or invalid Content-Type")]
    InvalidContentType,
    #[error("failed to read creditor response body: {0}")]
    BodyRead(#[from] axum::Error),
    #[error("creditor response body is not valid UTF-8")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("creditor response pacs.002 did not match dispatched payment")]
    UnexpectedPayload,
}

pub(crate) fn build_http_client() -> Client<HttpsConnector<HttpConnector>, Body> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    Client::builder(TokioExecutor::new()).build(https)
}

pub(crate) async fn run(clearing: ClearingStore, queue: DispatchQueue) {
    let client = build_http_client();
    let mut tick = interval(Duration::from_millis(50));
    let mut attempts = JoinSet::new();
    loop {
        tick.tick().await;
        while let Some(result) = attempts.try_join_next() {
            if let Err(error) = result {
                tracing::error!(%error, "creditor dispatch task failed");
            }
        }
        if attempts.len() >= 16 {
            continue;
        }
        match queue.claim_dispatch().await {
            Ok(Some(job)) => {
                let clearing = clearing.clone();
                let client = client.clone();
                attempts.spawn(async move {
                    match process(&clearing, &client, job).await {
                        Ok(()) | Err(StorageError::Clearing(ClearingError::InvalidState(_))) => {}
                        Err(error) => {
                            tracing::error!(%error, "could not finalize creditor outcome")
                        }
                    }
                });
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "could not claim creditor dispatch");
                tokio::time::sleep(Duration::from_secs(1)).await;
                tick.reset();
            }
        }
    }
}

async fn process(
    clearing: &ClearingStore,
    client: &Client<HttpsConnector<HttpConnector>, Body>,
    job: DispatchJob,
) -> Result<(), StorageError> {
    let key = job.payment_key()?;
    if job.remaining_ms <= 0 {
        clearing.timeout(&key).await?;
        return Ok(());
    }
    let attempt_budget = Duration::from_millis(job.remaining_ms.min(900) as u64);
    let dispatch_id = job.id;
    match timeout(attempt_budget, acknowledge(client, job)).await {
        Ok(Ok(pacs002::Decision::Accept)) => {
            clearing.accept(&key).await?;
        }
        Ok(Ok(pacs002::Decision::Reject)) => {
            clearing.reject(&key).await?;
        }
        Ok(Err(error)) => {
            tracing::warn!(%dispatch_id, %error, "creditor acknowledgment failed; will retry until deadline");
        }
        Err(_) => {
            tracing::debug!(%dispatch_id, "creditor acknowledgment attempt timed out");
        }
    }
    Ok(())
}

async fn acknowledge(
    client: &Client<HttpsConnector<HttpConnector>, Body>,
    job: DispatchJob,
) -> Result<pacs002::Decision, DispatchError> {
    let outbound_format = MessageFormat::from_media_type(&job.content_type)?;
    let expected_message_name = decode_pacs008_any(&job.payload, outbound_format)?
        .version()
        .message_name();
    let target_url = match (job.endpoint_url.as_deref(), job.port) {
        (Some(url), _) => url.to_string(),
        (None, Some(port)) => format!("http://127.0.0.1:{port}/v1/pacs008"),
        (None, None) => return Err(DispatchError::UnexpectedPayload),
    };
    let request = Request::post(target_url)
        .header(header::CONTENT_TYPE, job.content_type)
        .header(header::ACCEPT, "application/xml")
        .header("X-Clearing-Dispatch-Id", job.id.to_string())
        .body(Body::from(job.payload))?;
    let response = client.request(request).await?;
    if !response.status().is_success() {
        return Err(DispatchError::HttpStatus(response.status()));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .ok_or(DispatchError::InvalidContentType)?;
    if MessageFormat::from_media_type(content_type)? != MessageFormat::Xml {
        return Err(DispatchError::InvalidContentType);
    }
    let bytes = to_bytes(Body::new(response.into_body()), 64 * 1024).await?;
    let document: pacs002::Document = decode(from_utf8(&bytes)?, MessageFormat::Xml)?;
    let [transaction] = document.report.transactions.as_slice() else {
        return Err(DispatchError::UnexpectedPayload);
    };
    if document.namespace != pacs002::NAMESPACE
        || document
            .report
            .header
            .creditor
            .fin_instn_id
            .participant_id()
            != Some(job.creditor.as_str())
        || transaction.original_group.message_id != job.message_id
        || transaction.original_group.message_name != expected_message_name
        || transaction.end_to_end_id != job.end_to_end_id
    {
        return Err(DispatchError::UnexpectedPayload);
    }
    Ok(transaction.status)
}

pub(crate) async fn run_recalls(recalls: RecallStore) {
    let client = build_http_client();
    let mut tick = interval(Duration::from_millis(100));
    let mut attempts = JoinSet::new();
    loop {
        tick.tick().await;
        while let Some(result) = attempts.try_join_next() {
            if let Err(error) = result {
                tracing::error!(%error, "recall dispatch task failed");
            }
        }
        if attempts.len() >= 16 {
            continue;
        }
        match recalls.claim_dispatch().await {
            Ok(Some(job)) => {
                let recalls = recalls.clone();
                let client = client.clone();
                attempts.spawn(async move {
                    if let Err(error) = process_recall(&recalls, &client, job).await {
                        tracing::error!(%error, "could not finalize recall dispatch");
                    }
                });
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "could not claim recall dispatch");
                tokio::time::sleep(Duration::from_secs(1)).await;
                tick.reset();
            }
        }
    }
}

async fn process_recall(
    recalls: &RecallStore,
    client: &Client<HttpsConnector<HttpConnector>, Body>,
    job: RecallDispatchJob,
) -> Result<(), StorageError> {
    if job.remaining_ms <= 0 {
        // Keep the recall `pending` so the creditor can still resolve it manually via POST /v1/camt029.
        recalls.delete_dispatch(job.id).await?;
        return Ok(());
    }
    let attempt_budget = Duration::from_millis(job.remaining_ms.min(900) as u64);
    let dispatch_id = job.id;
    let case_id = job.case_id.clone();
    match timeout(attempt_budget, send_camt056(client, job)).await {
        Ok(Ok(Some((accepted, resolution_code)))) => {
            recalls
                .resolve_recall(&case_id, accepted, resolution_code.as_deref())
                .await?;
            recalls.delete_dispatch(dispatch_id).await?;
        }
        Ok(Ok(None)) => {
            // Creditor acknowledged receipt as pending (e.g. PDCR); stop pushing and wait for POST /v1/camt029.
            recalls.delete_dispatch(dispatch_id).await?;
        }
        Ok(Err(error)) => {
            tracing::warn!(%dispatch_id, %case_id, %error, "creditor camt.056 push failed; will retry until deadline");
        }
        Err(_) => {
            tracing::debug!(%dispatch_id, %case_id, "creditor camt.056 push attempt timed out");
        }
    }
    Ok(())
}

async fn send_camt056(
    client: &Client<HttpsConnector<HttpConnector>, Body>,
    job: RecallDispatchJob,
) -> Result<Option<(bool, Option<String>)>, DispatchError> {
    let request = Request::post(job.endpoint_url)
        .header(header::CONTENT_TYPE, job.content_type)
        .header(header::ACCEPT, "application/xml")
        .header("X-Clearing-Dispatch-Id", job.id.to_string())
        .body(Body::from(job.payload))?;
    let response = client.request(request).await?;
    if !response.status().is_success() {
        return Err(DispatchError::HttpStatus(response.status()));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .ok_or(DispatchError::InvalidContentType)?;
    if MessageFormat::from_media_type(content_type)? != MessageFormat::Xml {
        return Err(DispatchError::InvalidContentType);
    }
    let bytes = to_bytes(Body::new(response.into_body()), 64 * 1024).await?;
    let doc = decode_camt029(from_utf8(&bytes)?, MessageFormat::Xml)?;
    let resolution_code = doc
        .rsltn_of_invstgtn
        .cxl_dtls
        .first()
        .and_then(|d| d.tx_inf_and_sts.first())
        .and_then(|tx| tx.cxl_sts_rsn_inf.first())
        .and_then(|r| r.rsn.as_ref())
        .and_then(|r| r.cd.as_deref().or(r.prtry.as_deref()))
        .map(str::to_owned);
    match doc.confirmation() {
        Some("CNCL") => Ok(Some((true, resolution_code))),
        Some("RJCR") => Ok(Some((false, resolution_code))),
        Some("PDCR") | None => Ok(None),
        Some(_) => Err(DispatchError::UnexpectedPayload),
    }
}
