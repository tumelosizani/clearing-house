use std::fmt;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Currency, ParticipantBic, SwitchError};

/// Validated clearing participant identifier (8/11-char BIC or 1..=35-char scheme ID).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ParticipantId(String);

impl ParticipantId {
    pub fn new(id: impl Into<String>) -> Result<Self, SwitchError> {
        let id = id.into();
        if id.is_empty()
            || id.len() > 35
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(SwitchError::InvalidParticipant(id));
        }
        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ParticipantId {
    type Error = SwitchError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ParticipantId> for String {
    fn from(value: ParticipantId) -> Self {
        value.0
    }
}

impl From<ParticipantBic> for ParticipantId {
    fn from(bic: ParticipantBic) -> Self {
        Self(bic.as_str().to_string())
    }
}

impl AsRef<str> for ParticipantId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ParticipantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Institution classification for a clearing participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantKind {
    Bank,
    NonBank,
}

impl ParticipantKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bank => "bank",
            Self::NonBank => "non_bank",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "bank" => Some(Self::Bank),
            "non_bank" => Some(Self::NonBank),
            _ => None,
        }
    }
}

/// How a participant settles obligations in the clearing house.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SettlementAccess {
    /// Holds its own prefunded settlement position in `clearing_positions`.
    Direct,
    /// Indirect/sponsored participant settling through a direct sponsor participant.
    Sponsored { sponsor: ParticipantId },
}

/// Operational status of a participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantStatus {
    Active,
    Suspended,
}

impl ParticipantStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "active" => Some(Self::Active),
            "suspended" => Some(Self::Suspended),
            _ => None,
        }
    }
}

/// Configurable profile and scheme rules for a bank or non-bank participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantConfig {
    pub id: ParticipantId,
    pub name: String,
    pub kind: ParticipantKind,
    pub settlement: SettlementAccess,
    #[serde(default = "default_active_status")]
    pub status: ParticipantStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_currencies: Vec<Currency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tx_amount: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xmldsig_public_key: Option<String>,
}

fn default_active_status() -> ParticipantStatus {
    ParticipantStatus::Active
}

impl ParticipantConfig {
    /// Returns the participant ID whose `clearing_positions` row is debited/credited.
    pub fn settlement_participant(&self) -> &ParticipantId {
        match &self.settlement {
            SettlementAccess::Direct => &self.id,
            SettlementAccess::Sponsored { sponsor } => sponsor,
        }
    }

    /// Validates whether this participant can participate in a payment of `amount` in `currency`.
    pub fn validate_payment(
        &self,
        currency: &Currency,
        amount: Decimal,
    ) -> Result<(), SwitchError> {
        if self.status != ParticipantStatus::Active {
            return Err(SwitchError::ParticipantSuspended(self.id.to_string()));
        }
        if !self.supported_currencies.is_empty() && !self.supported_currencies.contains(currency) {
            return Err(SwitchError::UnsupportedCurrency(currency.0.clone()));
        }
        if let Some(max) = self.max_tx_amount
            && amount > max
        {
            return Err(SwitchError::LimitExceeded(amount.to_string()));
        }
        Ok(())
    }
}

/// Partial update payload for `PATCH /v1/participants/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantPatch {
    pub name: Option<String>,
    pub status: Option<ParticipantStatus>,
    pub settlement: Option<SettlementAccess>,
    pub endpoint_url: Option<Option<String>>,
    pub supported_currencies: Option<Vec<Currency>>,
    pub max_tx_amount: Option<Option<Decimal>>,
    pub xmldsig_public_key: Option<Option<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_participant_id_for_bics_and_non_banks() {
        assert!(ParticipantId::new("BANKUS33").is_ok());
        assert!(ParticipantId::new("FINTECH-01").is_ok());
        assert!(ParticipantId::new("MMO_ZA.1").is_ok());
        assert!(ParticipantId::new("").is_err());
        assert!(ParticipantId::new("BAD ID WITH SPACES").is_err());
        assert!(ParticipantId::new("A".repeat(36)).is_err());
    }

    #[test]
    fn enforces_status_currency_and_tx_limit() {
        let cfg = ParticipantConfig {
            id: ParticipantId::new("WALLETZA1").unwrap(),
            name: "Wallet ZA".into(),
            kind: ParticipantKind::NonBank,
            settlement: SettlementAccess::Sponsored {
                sponsor: ParticipantId::new("BANKGB2L").unwrap(),
            },
            status: ParticipantStatus::Active,
            endpoint_url: Some("http://127.0.0.1:8082/v1/pacs008".into()),
            supported_currencies: vec![Currency("ZAR".into())],
            max_tx_amount: Some(Decimal::new(5000, 0)),
            xmldsig_public_key: None,
        };

        assert_eq!(cfg.settlement_participant().as_str(), "BANKGB2L");
        assert!(
            cfg.validate_payment(&Currency("ZAR".into()), Decimal::new(100, 0))
                .is_ok()
        );
        assert_eq!(
            cfg.validate_payment(&Currency("USD".into()), Decimal::new(100, 0))
                .unwrap_err()
                .iso_reason_code(),
            "AM03"
        );
        assert_eq!(
            cfg.validate_payment(&Currency("ZAR".into()), Decimal::new(5001, 0))
                .unwrap_err()
                .iso_reason_code(),
            "AM02"
        );
    }
}
