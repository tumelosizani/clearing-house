use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use iso20022_codec::{MessageFormat, encode_camt053};
use serde::Deserialize;

use crate::{
    AppState,
    error::ApiError,
    http::{encode_status_response, negotiate_formats},
    security,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DnsQuery {
    batch_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DnsStatementQuery {
    bic: String,
}

pub(crate) async fn handle_dns_pacs008(
    State(AppState { dns, .. }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    Query(query): Query<DnsQuery>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let batch_id = query.batch_id.as_deref().unwrap_or("default");
    let outcome = dns
        .submit_pacs008(batch_id, &body, inbound, cert_bic)
        .await?;
    encode_status_response(
        &outcome.msg_id,
        &outcome.original_end_to_end_id,
        outcome.status,
        outcome.reason_code,
        outbound,
    )
}

pub(crate) async fn handle_dns_close(
    State(AppState { dns, .. }): State<AppState>,
    Query(query): Query<DnsQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (_, outbound) = negotiate_formats(&headers)?;
    let batch_id = query.batch_id.as_deref().unwrap_or("default");
    let statements = dns.close_batch(batch_id).await?;
    match outbound {
        MessageFormat::Json => Ok((StatusCode::OK, Json(statements)).into_response()),
        MessageFormat::Xml => {
            let first = statements
                .first()
                .ok_or_else(|| switch_app::AppError::BadRequest("empty DNS batch".into()))?;
            let xml = encode_camt053(first, MessageFormat::Xml)?;
            Ok((
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/xml")],
                xml,
            )
                .into_response())
        }
    }
}

pub(crate) async fn handle_dns_statement(
    State(AppState { dns, .. }): State<AppState>,
    Path(batch_id): Path<String>,
    Query(query): Query<DnsStatementQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (_, outbound) = negotiate_formats(&headers)?;
    let doc = dns.get_statement(&batch_id, query.bic).await?;
    let payload = encode_camt053(&doc, outbound)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, outbound.content_type())],
        payload,
    )
        .into_response())
}
