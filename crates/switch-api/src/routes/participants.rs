use axum::{
    Json,
    extract::{Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use switch_app::AppError;
use switch_domain::{Currency, ParticipantConfig, ParticipantKind, ParticipantPatch};

use crate::{AppState, error::ApiError};

#[derive(Debug, Deserialize)]
pub(crate) struct ListParticipantsQuery {
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenPositionRequest {
    pub currency: String,
    pub available: Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreditPositionRequest {
    pub currency: String,
    pub amount: Decimal,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BalanceResponse {
    pub available: Decimal,
    pub reserved: Decimal,
}

pub(crate) async fn require_admin_auth(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(expected) = state.admin_api_key.as_deref() else {
        return Ok(next.run(req).await);
    };

    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let header_key = req
        .headers()
        .get("X-Admin-Key")
        .and_then(|v| v.to_str().ok());

    let provided = bearer.or(header_key);
    if provided.is_some_and(|token| constant_time_eq(token.as_bytes(), expected.as_bytes())) {
        Ok(next.run(req).await)
    } else {
        Err(AppError::Unauthorized("missing or invalid admin credentials".into()).into())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) async fn handle_list_participants(
    State(AppState { participants, .. }): State<AppState>,
    Query(query): Query<ListParticipantsQuery>,
) -> Result<Json<Vec<ParticipantConfig>>, ApiError> {
    let kind = match query.kind.as_deref() {
        Some(raw) => Some(ParticipantKind::from_db_str(raw).ok_or_else(|| {
            AppError::BadRequest(format!("invalid kind '{raw}'; expected bank or non_bank"))
        })?),
        None => None,
    };
    Ok(Json(participants.list(kind).await?))
}

pub(crate) async fn handle_get_participant(
    State(AppState { participants, .. }): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ParticipantConfig>, ApiError> {
    Ok(Json(participants.get(&id).await?))
}

pub(crate) async fn handle_register_participant(
    State(AppState { participants, .. }): State<AppState>,
    Json(config): Json<ParticipantConfig>,
) -> Result<impl IntoResponse, ApiError> {
    let saved = participants.register(config).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

pub(crate) async fn handle_update_participant(
    State(AppState { participants, .. }): State<AppState>,
    Path(id): Path<String>,
    Json(patch): Json<ParticipantPatch>,
) -> Result<Json<ParticipantConfig>, ApiError> {
    Ok(Json(participants.update(&id, patch).await?))
}

pub(crate) async fn handle_open_position(
    State(AppState { participants, .. }): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<OpenPositionRequest>,
) -> Result<StatusCode, ApiError> {
    participants
        .open_position(&id, Currency(req.currency), req.available)
        .await?;
    Ok(StatusCode::CREATED)
}

pub(crate) async fn handle_credit_position(
    State(AppState { participants, .. }): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreditPositionRequest>,
) -> Result<Json<BalanceResponse>, ApiError> {
    let balance = participants
        .credit_position(&id, Currency(req.currency), req.amount)
        .await?;
    Ok(Json(BalanceResponse {
        available: balance.available,
        reserved: balance.reserved,
    }))
}
