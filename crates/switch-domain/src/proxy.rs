use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ParticipantId;

/// Supported proxy/alias namespaces for instant payment addressing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AliasType {
    Mobile,
    Email,
    PayId,
}

impl AliasType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mobile => "mobile",
            Self::Email => "email",
            Self::PayId => "payid",
        }
    }
}

impl FromStr for AliasType {
    type Err = ProxyError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mobile" => Ok(Self::Mobile),
            "email" => Ok(Self::Email),
            "payid" => Ok(Self::PayId),
            other => Err(ProxyError::UnsupportedAliasType(other.to_string())),
        }
    }
}

/// Normalized proxy alias key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProxyAlias {
    pub alias_type: AliasType,
    pub value: String,
}

impl ProxyAlias {
    pub fn new(alias_type: AliasType, value: impl Into<String>) -> Result<Self, ProxyError> {
        let trimmed = value.into().trim().to_string();
        if trimmed.is_empty() {
            return Err(ProxyError::EmptyAliasValue);
        }
        let normalized = match alias_type {
            AliasType::Email | AliasType::PayId => trimmed.to_ascii_lowercase(),
            AliasType::Mobile => trimmed,
        };
        Ok(Self {
            alias_type,
            value: normalized,
        })
    }
}

/// Target clearing participant and account resolved from a proxy alias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedAccount {
    pub bic: ParticipantId,
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("unsupported alias type: {0}")]
    UnsupportedAliasType(String),
    #[error("alias value must not be empty")]
    EmptyAliasValue,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_email_and_payid_aliases() {
        let email = ProxyAlias::new(AliasType::Email, "  Alice@Example.COM ").unwrap();
        assert_eq!(email.value, "alice@example.com");

        let payid = ProxyAlias::new(AliasType::PayId, "Alice.Pay@Bank").unwrap();
        assert_eq!(payid.value, "alice.pay@bank");

        assert!(matches!(
            ProxyAlias::new(AliasType::Mobile, "   "),
            Err(ProxyError::EmptyAliasValue)
        ));
    }

    #[test]
    fn parses_alias_types() {
        assert_eq!("mobile".parse::<AliasType>().unwrap(), AliasType::Mobile);
        assert_eq!("PAYID".parse::<AliasType>().unwrap(), AliasType::PayId);
        assert!("iban".parse::<AliasType>().is_err());
    }
}
