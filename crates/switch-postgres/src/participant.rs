use rust_decimal::Decimal;
use sqlx::PgPool;
use switch_domain::{
    Currency, ParticipantConfig, ParticipantId, ParticipantKind, ParticipantPatch,
    ParticipantStatus, SettlementAccess, SwitchError,
};

use crate::StorageError;

#[derive(Debug, Clone)]
pub struct ParticipantStore {
    pool: PgPool,
}

#[derive(sqlx::FromRow)]
struct ParticipantRow {
    id: String,
    name: String,
    kind: String,
    settlement_mode: String,
    sponsor_id: Option<String>,
    status: String,
    endpoint_url: Option<String>,
    supported_currencies: Vec<String>,
    max_tx_amount: Option<Decimal>,
    xmldsig_public_key: Option<String>,
}

impl ParticipantRow {
    fn into_config(self) -> Result<ParticipantConfig, StorageError> {
        let id = ParticipantId::new(self.id).map_err(switch_domain::ClearingError::from)?;
        let kind = ParticipantKind::from_db_str(&self.kind).ok_or(StorageError::InvalidPayment)?;
        let status =
            ParticipantStatus::from_db_str(&self.status).ok_or(StorageError::InvalidPayment)?;
        let settlement = match (self.settlement_mode.as_str(), self.sponsor_id) {
            ("direct", None) => SettlementAccess::Direct,
            ("sponsored", Some(sponsor)) => SettlementAccess::Sponsored {
                sponsor: ParticipantId::new(sponsor).map_err(switch_domain::ClearingError::from)?,
            },
            _ => return Err(StorageError::InvalidPayment),
        };
        Ok(ParticipantConfig {
            id,
            name: self.name,
            kind,
            settlement,
            status,
            endpoint_url: self.endpoint_url,
            supported_currencies: self
                .supported_currencies
                .into_iter()
                .map(Currency)
                .collect(),
            max_tx_amount: self.max_tx_amount,
            xmldsig_public_key: self.xmldsig_public_key,
        })
    }
}

impl ParticipantStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn upsert(&self, config: &ParticipantConfig) -> Result<(), StorageError> {
        let (settlement_mode, sponsor_id) = match &config.settlement {
            SettlementAccess::Direct => ("direct", None),
            SettlementAccess::Sponsored { sponsor } => ("sponsored", Some(sponsor.as_str())),
        };
        let currencies: Vec<&str> = config
            .supported_currencies
            .iter()
            .map(|c| c.0.as_str())
            .collect();

        sqlx::query(
            "INSERT INTO participants (
                id, name, kind, settlement_mode, sponsor_id, status,
                endpoint_url, supported_currencies, max_tx_amount, xmldsig_public_key
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             ON CONFLICT (id) DO UPDATE SET
                name = EXCLUDED.name,
                kind = EXCLUDED.kind,
                settlement_mode = EXCLUDED.settlement_mode,
                sponsor_id = EXCLUDED.sponsor_id,
                status = EXCLUDED.status,
                endpoint_url = EXCLUDED.endpoint_url,
                supported_currencies = EXCLUDED.supported_currencies,
                max_tx_amount = EXCLUDED.max_tx_amount,
                xmldsig_public_key = EXCLUDED.xmldsig_public_key,
                updated_at = CURRENT_TIMESTAMP",
        )
        .bind(config.id.as_str())
        .bind(&config.name)
        .bind(config.kind.as_str())
        .bind(settlement_mode)
        .bind(sponsor_id)
        .bind(config.status.as_str())
        .bind(config.endpoint_url.as_deref())
        .bind(&currencies)
        .bind(config.max_tx_amount)
        .bind(config.xmldsig_public_key.as_deref())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Seeds direct participants first, then sponsored participants so sponsor foreign keys succeed.
    pub async fn seed_from_configs(
        &self,
        configs: &[ParticipantConfig],
    ) -> Result<(), StorageError> {
        for cfg in configs
            .iter()
            .filter(|c| matches!(c.settlement, SettlementAccess::Direct))
        {
            self.upsert(cfg).await?;
        }
        for cfg in configs
            .iter()
            .filter(|c| matches!(c.settlement, SettlementAccess::Sponsored { .. }))
        {
            self.upsert(cfg).await?;
        }
        Ok(())
    }

    pub async fn get(&self, id: &ParticipantId) -> Result<Option<ParticipantConfig>, StorageError> {
        let row = sqlx::query_as::<_, ParticipantRow>(
            "SELECT id, name, kind, settlement_mode, sponsor_id, status,
                    endpoint_url, supported_currencies, max_tx_amount, xmldsig_public_key
             FROM participants
             WHERE id = $1",
        )
        .bind(id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        row.map(ParticipantRow::into_config).transpose()
    }

    pub async fn list(
        &self,
        kind: Option<ParticipantKind>,
    ) -> Result<Vec<ParticipantConfig>, StorageError> {
        let rows = match kind {
            Some(k) => {
                sqlx::query_as::<_, ParticipantRow>(
                    "SELECT id, name, kind, settlement_mode, sponsor_id, status,
                            endpoint_url, supported_currencies, max_tx_amount, xmldsig_public_key
                     FROM participants
                     WHERE kind = $1
                     ORDER BY id",
                )
                .bind(k.as_str())
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as::<_, ParticipantRow>(
                    "SELECT id, name, kind, settlement_mode, sponsor_id, status,
                            endpoint_url, supported_currencies, max_tx_amount, xmldsig_public_key
                     FROM participants
                     ORDER BY id",
                )
                .fetch_all(&self.pool)
                .await?
            }
        };
        rows.into_iter().map(ParticipantRow::into_config).collect()
    }

    pub async fn count(&self) -> Result<i64, StorageError> {
        let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM participants")
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    pub async fn update(
        &self,
        id: &ParticipantId,
        patch: ParticipantPatch,
    ) -> Result<Option<ParticipantConfig>, StorageError> {
        let Some(mut existing) = self.get(id).await? else {
            return Ok(None);
        };
        if let Some(name) = patch.name {
            existing.name = name;
        }
        if let Some(status) = patch.status {
            existing.status = status;
        }
        if let Some(settlement) = patch.settlement {
            if let SettlementAccess::Sponsored { ref sponsor } = settlement
                && sponsor == id
            {
                return Err(
                    switch_domain::ClearingError::from(SwitchError::InvalidParticipant(
                        sponsor.to_string(),
                    ))
                    .into(),
                );
            }
            existing.settlement = settlement;
        }
        if let Some(endpoint_url) = patch.endpoint_url {
            existing.endpoint_url = endpoint_url;
        }
        if let Some(currencies) = patch.supported_currencies {
            existing.supported_currencies = currencies;
        }
        if let Some(max_tx_amount) = patch.max_tx_amount {
            existing.max_tx_amount = max_tx_amount;
        }
        if let Some(xmldsig_public_key) = patch.xmldsig_public_key {
            existing.xmldsig_public_key = xmldsig_public_key;
        }
        self.upsert(&existing).await?;
        Ok(Some(existing))
    }
}
