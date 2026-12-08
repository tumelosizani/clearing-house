use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use iso20022_codec::{Camt029Document, MessageFormat, encode_camt029};
use serde::Serialize;

use crate::{
    AppState,
    error::ApiError,
    http::{negotiate_accept, negotiate_formats},
    security,
};

pub(crate) async fn handle_camt056(
    State(AppState { recalls, .. }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let resolution = recalls.submit_camt056(&body, inbound, cert_bic).await?;
    encode_camt029_response(&resolution, outbound)
}

pub(crate) async fn handle_camt029(
    State(AppState { recalls, .. }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let resolution = recalls.resolve_camt029(&body, inbound, cert_bic).await?;
    encode_camt029_response(&resolution, outbound)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecallView {
    case_id: String,
    debtor: String,
    end_to_end_id: String,
    status: &'static str,
    reason_code: Option<String>,
    resolution_code: Option<String>,
}

pub(crate) async fn handle_get_recall(
    State(AppState { recalls, .. }): State<AppState>,
    Path(case_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let record = recalls.get_recall(&case_id).await?;
    let _outbound = negotiate_accept(&headers, MessageFormat::Json);
    let view = RecallView {
        case_id: record.case_id,
        debtor: record.debtor,
        end_to_end_id: record.end_to_end_id,
        status: record.status.as_str(),
        reason_code: record.reason_code,
        resolution_code: record.resolution_code,
    };
    Ok((StatusCode::OK, Json(view)).into_response())
}

fn encode_camt029_response(
    doc: &Camt029Document,
    outbound: MessageFormat,
) -> Result<Response, ApiError> {
    let payload = encode_camt029(doc, outbound)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, outbound.content_type())],
        payload,
    )
        .into_response())
}
