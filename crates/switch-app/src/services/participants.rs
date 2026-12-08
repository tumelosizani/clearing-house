use rust_decimal::Decimal;
use switch_domain::{
    Balance, ClearingError, Currency, ParticipantConfig, ParticipantId, ParticipantKind,
    ParticipantPatch, ParticipantStatus, SettlementAccess, SwitchError,
};
use switch_postgres::{ClearingStore, ParticipantStore};

use crate::{config::ParticipantsFileConfig, error::AppError};

#[derive(Debug, Clone)]
pub struct ResolvedPaymentRouting {
    pub settlement_debtor: ParticipantId,
    pub settlement_creditor: ParticipantId,
    pub creditor_endpoint_url: Option<String>,
}

#[derive(Clone)]
pub struct ParticipantService {
    pub participants: ParticipantStore,
    pub clearing: ClearingStore,
}

impl ParticipantService {
    pub async fn seed_config(&self, config: &ParticipantsFileConfig) -> Result<(), AppError> {
        for participant in &config.participants {
            if let SettlementAccess::Sponsored { sponsor } = &participant.settlement {
                if sponsor == &participant.id {
                    return Err(AppError::BadRequest(format!(
                        "participant {} cannot sponsor itself",
                        participant.id
                    )));
                }
                let sponsor_exists = config
                    .participants
                    .iter()
                    .any(|p| &p.id == sponsor && matches!(p.settlement, SettlementAccess::Direct));
                if !sponsor_exists && self.participants.get(sponsor).await?.is_none() {
                    return Err(AppError::BadRequest(format!(
                        "sponsor {} for {} must be a direct participant",
                        sponsor, participant.id
                    )));
                }
            }
        }
        self.participants
            .seed_from_configs(&config.participants)
            .await?;

        for bal in &config.opening_balances {
            match self
                .clearing
                .open_position(&bal.participant, &bal.currency, bal.available)
                .await
            {
                Ok(())
                | Err(switch_postgres::StorageError::Clearing(ClearingError::DuplicatePosition)) => {
                }
                Err(err) => return Err(err.into()),
            }
        }
        Ok(())
    }

    pub async fn register(&self, config: ParticipantConfig) -> Result<ParticipantConfig, AppError> {
        self.validate_sponsor(&config.id, &config.settlement)
            .await?;
        self.participants.upsert(&config).await?;
        Ok(config)
    }

    pub async fn get(&self, id: &str) -> Result<ParticipantConfig, AppError> {
        let id = ParticipantId::new(id)?;
        self.participants
            .get(&id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("participant {id} not found")))
    }

    pub async fn list(
        &self,
        kind: Option<ParticipantKind>,
    ) -> Result<Vec<ParticipantConfig>, AppError> {
        Ok(self.participants.list(kind).await?)
    }

    pub async fn update(
        &self,
        id: &str,
        patch: ParticipantPatch,
    ) -> Result<ParticipantConfig, AppError> {
        let id = ParticipantId::new(id)?;
        if let Some(ref settlement) = patch.settlement {
            self.validate_sponsor(&id, settlement).await?;
        }
        self.participants
            .update(&id, patch)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("participant {id} not found")))
    }

    pub async fn open_position(
        &self,
        id: &str,
        currency: Currency,
        available: Decimal,
    ) -> Result<(), AppError> {
        let id = ParticipantId::new(id)?;
        if let Some(participant) = self.participants.get(&id).await?
            && matches!(participant.settlement, SettlementAccess::Sponsored { .. })
        {
            return Err(AppError::BadRequest(format!(
                "sponsored participant {id} settles via its sponsor and cannot hold a direct position"
            )));
        }
        self.clearing
            .open_position(&id, &currency, available)
            .await?;
        Ok(())
    }

    pub async fn credit_position(
        &self,
        id: &str,
        currency: Currency,
        amount: Decimal,
    ) -> Result<Balance, AppError> {
        let id = ParticipantId::new(id)?;
        if let Some(participant) = self.participants.get(&id).await?
            && matches!(participant.settlement, SettlementAccess::Sponsored { .. })
        {
            return Err(AppError::BadRequest(format!(
                "sponsored participant {id} settles via its sponsor and cannot be credited directly"
            )));
        }
        Ok(self
            .clearing
            .credit_position(&id, &currency, amount)
            .await?)
    }

    /// Resolves settlement participants and creditor endpoint URL when participants are registered.
    /// Returns `Ok(None)` when the `participants` table is empty (legacy unseeded mode).
    pub async fn resolve_payment_routing(
        &self,
        debtor: &ParticipantId,
        creditor: &ParticipantId,
        currency: &Currency,
        amount: Decimal,
    ) -> Result<Option<ResolvedPaymentRouting>, switch_postgres::StorageError> {
        if self.participants.count().await? == 0 {
            return Ok(None);
        }

        let debtor_cfg = self.participants.get(debtor).await?.ok_or_else(|| {
            ClearingError::from(SwitchError::InvalidParticipant(debtor.to_string()))
        })?;
        debtor_cfg
            .validate_payment(currency, amount)
            .map_err(ClearingError::from)?;

        let creditor_cfg = self.participants.get(creditor).await?.ok_or_else(|| {
            ClearingError::from(SwitchError::InvalidParticipant(creditor.to_string()))
        })?;
        creditor_cfg
            .validate_payment(currency, amount)
            .map_err(ClearingError::from)?;

        Ok(Some(ResolvedPaymentRouting {
            settlement_debtor: debtor_cfg.settlement_participant().clone(),
            settlement_creditor: creditor_cfg.settlement_participant().clone(),
            creditor_endpoint_url: creditor_cfg.endpoint_url,
        }))
    }

    pub async fn is_sponsor_of(&self, sponsor_id: &str, participant_id: &str) -> bool {
        let Ok(id) = ParticipantId::new(participant_id) else {
            return false;
        };
        let Ok(Some(cfg)) = self.participants.get(&id).await else {
            return false;
        };
        matches!(
            cfg.settlement,
            SettlementAccess::Sponsored { ref sponsor } if sponsor.as_str() == sponsor_id
        )
    }

    async fn validate_sponsor(
        &self,
        id: &ParticipantId,
        settlement: &SettlementAccess,
    ) -> Result<(), AppError> {
        let SettlementAccess::Sponsored { sponsor } = settlement else {
            return Ok(());
        };
        if sponsor == id {
            return Err(AppError::BadRequest(
                "participant cannot sponsor itself".into(),
            ));
        }
        let sponsor_cfg = self.participants.get(sponsor).await?.ok_or_else(|| {
            AppError::BadRequest(format!("sponsor participant {sponsor} does not exist"))
        })?;
        if !matches!(sponsor_cfg.settlement, SettlementAccess::Direct)
            || sponsor_cfg.status != ParticipantStatus::Active
        {
            return Err(AppError::BadRequest(format!(
                "sponsor participant {sponsor} must be direct and active"
            )));
        }
        Ok(())
    }
}
