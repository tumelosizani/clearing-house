use sqlx::PgPool;
use switch_domain::{ClearingError, ParticipantId, ProxyAlias, ResolvedAccount};

use crate::StorageError;

#[derive(Debug, Clone)]
pub struct AliasStore {
    pool: PgPool,
}

impl AliasStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn register_alias(
        &self,
        alias: &ProxyAlias,
        account: &ResolvedAccount,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO proxy_aliases (alias_type, alias_value, bic, account_id, display_name)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (alias_type, alias_value) DO UPDATE
             SET bic = EXCLUDED.bic,
                 account_id = EXCLUDED.account_id,
                 display_name = EXCLUDED.display_name,
                 updated_at = CURRENT_TIMESTAMP",
        )
        .bind(alias.alias_type.as_str())
        .bind(&alias.value)
        .bind(account.bic.as_str())
        .bind(&account.account_id)
        .bind(&account.display_name)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn resolve_alias(
        &self,
        alias: &ProxyAlias,
    ) -> Result<Option<ResolvedAccount>, StorageError> {
        let row = sqlx::query_as::<_, (String, String, Option<String>)>(
            "SELECT bic, account_id, display_name FROM proxy_aliases
             WHERE alias_type = $1 AND alias_value = $2",
        )
        .bind(alias.alias_type.as_str())
        .bind(&alias.value)
        .fetch_optional(&self.pool)
        .await?;

        row.map(|(bic, account_id, display_name)| {
            Ok(ResolvedAccount {
                bic: ParticipantId::new(bic).map_err(ClearingError::from)?,
                account_id,
                display_name,
            })
        })
        .transpose()
    }

    pub async fn delete_alias(&self, alias: &ProxyAlias) -> Result<bool, StorageError> {
        let res =
            sqlx::query("DELETE FROM proxy_aliases WHERE alias_type = $1 AND alias_value = $2")
                .bind(alias.alias_type.as_str())
                .bind(&alias.value)
                .execute(&self.pool)
                .await?;
        Ok(res.rows_affected() > 0)
    }
}
