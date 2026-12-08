use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use switch_domain::AliasType;

use crate::{AppState, error::ApiError};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RegisterAliasRequest {
    alias_type: AliasType,
    alias_value: String,
    bic: String,
    account_id: String,
    display_name: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ResolveAliasQuery {
    #[serde(rename = "type")]
    alias_type: String,
    value: String,
}

pub(crate) async fn handle_register_alias(
    State(AppState { aliases, .. }): State<AppState>,
    Json(req): Json<RegisterAliasRequest>,
) -> Result<Response, ApiError> {
    let account = aliases
        .register(
            req.alias_type,
            req.alias_value,
            req.bic,
            req.account_id,
            req.display_name,
        )
        .await?;
    Ok((StatusCode::CREATED, Json(account)).into_response())
}

pub(crate) async fn handle_resolve_alias(
    State(AppState { aliases, .. }): State<AppState>,
    Query(query): Query<ResolveAliasQuery>,
) -> Result<Response, ApiError> {
    let account = aliases.resolve(&query.alias_type, query.value).await?;
    Ok((StatusCode::OK, Json(account)).into_response())
}
