use std::path::Path;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use switch_domain::{Currency, ParticipantConfig, ParticipantId};

use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpeningBalanceConfig {
    pub participant: ParticipantId,
    pub currency: Currency,
    pub available: Decimal,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantsFileConfig {
    #[serde(default)]
    pub participants: Vec<ParticipantConfig>,
    #[serde(default)]
    pub opening_balances: Vec<OpeningBalanceConfig>,
}

impl ParticipantsFileConfig {
    pub fn from_toml_str(raw: &str) -> Result<Self, AppError> {
        toml::from_str(raw)
            .map_err(|e| AppError::BadRequest(format!("invalid participants TOML config: {e}")))
    }

    pub fn from_json_str(raw: &str) -> Result<Self, AppError> {
        serde_json::from_str(raw)
            .map_err(|e| AppError::BadRequest(format!("invalid participants JSON config: {e}")))
    }

    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self, AppError> {
        let path = path.as_ref();
        let raw = std::fs::read_to_string(path).map_err(|e| {
            AppError::Internal(format!(
                "failed to read participants config {}: {e}",
                path.display()
            ))
        })?;
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("json") => Self::from_json_str(&raw),
            _ => Self::from_toml_str(&raw),
        }
    }
}

#[cfg(test)]
mod tests {
    use switch_domain::{ParticipantKind, SettlementAccess};

    use super::*;

    #[test]
    fn parses_toml_with_banks_and_non_banks() {
        let toml = r#"
[[participants]]
id = "BANKUS33"
name = "US Bank"
kind = "bank"
settlement = { mode = "direct" }
endpointUrl = "http://127.0.0.1:8081/v1/pacs008"
supportedCurrencies = ["USD", "ZAR"]
maxTxAmount = "1000000.00"

[[participants]]
id = "FINTECH01"
name = "Direct Fintech PSP"
kind = "non_bank"
settlement = { mode = "direct" }
endpointUrl = "http://127.0.0.1:8082/v1/pacs008"
supportedCurrencies = ["ZAR"]
maxTxAmount = "50000.00"

[[participants]]
id = "WALLETZA1"
name = "Sponsored Mobile Wallet"
kind = "non_bank"
settlement = { mode = "sponsored", sponsor = "BANKUS33" }
endpointUrl = "http://127.0.0.1:8083/v1/pacs008"
supportedCurrencies = ["ZAR"]
maxTxAmount = "5000.00"

[[openingBalances]]
participant = "BANKUS33"
currency = "USD"
available = "100000.00"
"#;

        let parsed = ParticipantsFileConfig::from_toml_str(toml).unwrap();
        assert_eq!(parsed.participants.len(), 3);
        assert_eq!(parsed.participants[0].kind, ParticipantKind::Bank);
        assert_eq!(parsed.participants[1].kind, ParticipantKind::NonBank);
        assert_eq!(
            parsed.participants[2].settlement,
            SettlementAccess::Sponsored {
                sponsor: ParticipantId::new("BANKUS33").unwrap()
            }
        );
        assert_eq!(parsed.opening_balances.len(), 1);
    }

    #[test]
    fn parses_json_participants_config() {
        let json = r#"{
            "participants": [
                {
                    "id": "FINTECH01",
                    "name": "Fintech",
                    "kind": "non_bank",
                    "settlement": { "mode": "direct" }
                }
            ]
        }"#;
        let parsed = ParticipantsFileConfig::from_json_str(json).unwrap();
        assert_eq!(parsed.participants.len(), 1);
        assert_eq!(parsed.participants[0].id.as_str(), "FINTECH01");
    }
}
