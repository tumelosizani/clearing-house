use switch_domain::{AliasType, ParticipantId, ProxyAlias, ResolvedAccount};
use switch_postgres::AliasStore;

use crate::error::AppError;

#[derive(Clone)]
pub struct AliasService {
    pub aliases: AliasStore,
}

impl AliasService {
    pub async fn register(
        &self,
        alias_type: AliasType,
        alias_value: String,
        bic: String,
        account_id: String,
        display_name: Option<String>,
    ) -> Result<ResolvedAccount, AppError> {
        let alias = ProxyAlias::new(alias_type, alias_value)?;
        let bic = ParticipantId::new(bic)?;
        if account_id.trim().is_empty() {
            return Err(AppError::BadRequest("accountId must not be empty".into()));
        }
        let account = ResolvedAccount {
            bic,
            account_id,
            display_name,
        };
        self.aliases.register_alias(&alias, &account).await?;
        Ok(account)
    }

    pub async fn resolve(
        &self,
        alias_type: &str,
        value: String,
    ) -> Result<ResolvedAccount, AppError> {
        let alias_type = alias_type.parse::<AliasType>()?;
        let alias = ProxyAlias::new(alias_type, value)?;
        self.aliases
            .resolve_alias(&alias)
            .await?
            .ok_or_else(|| AppError::NotFound("alias not found".into()))
    }
}
