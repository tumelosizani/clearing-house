use serde::{Deserialize, Serialize};
use thiserror::Error;

mod clearing;
mod dns;
mod participant;
mod proxy;
pub use clearing::{
    Balance, ClearingError, ClearingHouse, Payment, PaymentInstruction, PaymentKey, Rejection,
};
pub use dns::{DnsBatch, NetPosition};
pub use participant::{
    ParticipantConfig, ParticipantId, ParticipantKind, ParticipantPatch, ParticipantStatus,
    SettlementAccess,
};
pub use proxy::{AliasType, ProxyAlias, ProxyError, ResolvedAccount};

/// Validated Bank Identifier Code (BIC) for a clearing participant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParticipantBic(String);

impl ParticipantBic {
    pub fn new(bic: impl Into<String>) -> Result<Self, SwitchError> {
        let bic = bic.into();
        if bic.len() != 8 && bic.len() != 11 {
            return Err(SwitchError::InvalidParticipant(bic));
        }
        Ok(Self(bic))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unique end-to-end payment reference used for idempotency.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EndToEndId(pub String);

/// ISO 4217 currency code.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Currency(pub String);

/// Lifecycle state of an instant clearing instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementState {
    Pending,
    Reserved,
    Settled,
    Rejected,
    Returned,
}

/// Domain errors mapped to ISO 20022 External Status Reason Codes.
#[derive(Debug, Error)]
pub enum SwitchError {
    #[error("insufficient liquidity (AM04)")]
    InsufficientLiquidity,
    #[error("invalid participant (AC01): {0}")]
    InvalidParticipant(String),
    #[error("duplicate end-to-end ID (DU03): {0}")]
    DuplicateTransaction(String),
    #[error("downstream settlement timeout (AB05)")]
    Timeout,
    #[error("transaction amount exceeds participant limit (AM02): {0}")]
    LimitExceeded(String),
    #[error("currency not supported by participant (AM03): {0}")]
    UnsupportedCurrency(String),
    #[error("participant is suspended (AG01): {0}")]
    ParticipantSuspended(String),
}

impl SwitchError {
    /// Returns the corresponding ISO 20022 External Status Reason Code.
    pub fn iso_reason_code(&self) -> &'static str {
        match self {
            Self::InsufficientLiquidity => "AM04",
            Self::InvalidParticipant(_) => "AC01",
            Self::DuplicateTransaction(_) => "DU03",
            Self::Timeout => "AB05",
            Self::LimitExceeded(_) => "AM02",
            Self::UnsupportedCurrency(_) => "AM03",
            Self::ParticipantSuspended(_) => "AG01",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bic_length() {
        assert!(ParticipantBic::new("ABSAZAJJ").is_ok());
        assert!(ParticipantBic::new("BAD").is_err());
    }

    #[test]
    fn maps_iso_reason_codes() {
        assert_eq!(SwitchError::InsufficientLiquidity.iso_reason_code(), "AM04");
        assert_eq!(SwitchError::Timeout.iso_reason_code(), "AB05");
    }
}
