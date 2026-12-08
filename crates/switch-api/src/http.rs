use axum::{
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use iso20022_codec::{MessageFormat, Pacs002, TransactionStatus, encode_pacs002};

use crate::error::ApiError;

/// Resolves the inbound format from `Content-Type` (defaults to XML) and the
/// outbound format from `Accept` (defaults to the inbound format).
pub(crate) fn negotiate_formats(
    headers: &HeaderMap,
) -> Result<(MessageFormat, MessageFormat), ApiError> {
    let inbound = match headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        Some(ct) => MessageFormat::from_media_type(ct)?,
        None => MessageFormat::Xml,
    };

    let outbound = negotiate_accept(headers, inbound);

    Ok((inbound, outbound))
}

/// Resolves the outbound format from `Accept`, falling back to `default`.
pub(crate) fn negotiate_accept(headers: &HeaderMap, default: MessageFormat) -> MessageFormat {
    match headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) {
        Some(accept) if accept.trim() != "*/*" => {
            MessageFormat::from_media_type(accept).unwrap_or(default)
        }
        _ => default,
    }
}

pub(crate) fn encode_status_response(
    msg_id: &str,
    original_end_to_end_id: &str,
    status: TransactionStatus,
    reason_code: Option<&str>,
    outbound: MessageFormat,
) -> Result<Response, ApiError> {
    let status_report = Pacs002 {
        msg_id: format!("STS-{msg_id}"),
        original_end_to_end_id: original_end_to_end_id.to_owned(),
        status,
        reason_code: reason_code.map(str::to_owned),
    };

    let payload = encode_pacs002(&status_report, outbound)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, outbound.content_type())],
        payload,
    )
        .into_response())
}
