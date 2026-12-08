use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use iso20022_codec::{MessageFormat, TransactionStatus};
use switch_app::PaymentView;
use switch_domain::SettlementState;

use crate::{
    AppState,
    error::ApiError,
    http::{encode_status_response, negotiate_accept, negotiate_formats},
    security,
};

pub(crate) async fn handle_pacs008(
    State(AppState { payments, .. }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let outcome = payments.submit_pacs008(&body, inbound, cert_bic).await?;
    encode_status_response(
        &outcome.msg_id,
        &outcome.original_end_to_end_id,
        outcome.status,
        outcome.reason_code,
        outbound,
    )
}

pub(crate) async fn handle_pacs004(
    State(AppState { payments, .. }): State<AppState>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let outcome = payments.return_pacs004(&body, inbound).await?;
    encode_status_response(
        &outcome.msg_id,
        &outcome.original_end_to_end_id,
        outcome.status,
        outcome.reason_code,
        outbound,
    )
}

pub(crate) async fn handle_pacs028(
    State(AppState { payments, .. }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let outcome = payments
        .query_status_pacs028(&body, inbound, cert_bic)
        .await?;
    encode_status_response(
        &outcome.msg_id,
        &outcome.original_end_to_end_id,
        outcome.status,
        outcome.reason_code,
        outbound,
    )
}

pub(crate) async fn handle_pacs009(
    State(AppState {
        payments,
        settlement_authority_bic,
        ..
    }): State<AppState>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
    body: String,
) -> Result<Response, ApiError> {
    let (inbound, outbound) = negotiate_formats(&headers)?;
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let outcome = payments
        .submit_pacs009(
            &body,
            inbound,
            cert_bic,
            settlement_authority_bic.as_deref(),
        )
        .await?;
    encode_status_response(
        &outcome.msg_id,
        &outcome.original_end_to_end_id,
        outcome.status,
        outcome.reason_code,
        outbound,
    )
}

pub(crate) async fn handle_get_payment(
    State(AppState { payments, .. }): State<AppState>,
    Path((debtor, end_to_end_id)): Path<(String, String)>,
    auth: Option<Extension<security::AuthenticatedParticipant>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let cert_bic = auth
        .as_ref()
        .and_then(|Extension(participant)| participant.0.as_deref());
    let payment = payments
        .get_payment(&debtor, &end_to_end_id, cert_bic)
        .await?;
    let outbound = negotiate_accept(&headers, MessageFormat::Json);
    let view = PaymentView::from(&payment);

    match outbound {
        MessageFormat::Json => Ok((StatusCode::OK, Json(view)).into_response()),
        MessageFormat::Xml => {
            let status = match payment.state {
                SettlementState::Pending | SettlementState::Reserved => {
                    TransactionStatus::AcceptedCustomerProfile
                }
                SettlementState::Settled | SettlementState::Returned => {
                    TransactionStatus::AcceptedSettlementCompleted
                }
                SettlementState::Rejected => TransactionStatus::Rejected,
            };
            encode_status_response(
                &view.end_to_end_id,
                &view.end_to_end_id,
                status,
                view.reason_code.as_deref(),
                MessageFormat::Xml,
            )
        }
    }
}
