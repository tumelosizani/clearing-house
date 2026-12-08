use serde::{Deserialize, Serialize};

use crate::pacs008::{
    ActiveCurrencyAndAmount, BranchAndFinancialInstitutionIdentification8, SettlementInstruction15,
};

/// Official ISO 20022 `pacs.004.001.14` XML namespace.
pub const PACS_004_V14_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.004.001.14";

/// Official ISO 20022 `pacs.004.001.15` XML namespace.
pub const PACS_004_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.004.001.15";

/// Supported `pacs.004` message versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pacs004Version {
    V14,
    V15,
}

impl Pacs004Version {
    /// Metadata registry for all supported `pacs.004` versions: `(version, message_name, namespace)`.
    pub const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::V14, "pacs.004.001.14", PACS_004_V14_NAMESPACE),
        (Self::V15, "pacs.004.001.15", PACS_004_NAMESPACE),
    ];

    /// Returns the ISO 20022 message definition identifier (e.g. `pacs.004.001.15`).
    pub fn message_name(self) -> &'static str {
        Self::ALL
            .iter()
            .find_map(|&(v, name, _)| (v == self).then_some(name))
            .expect("all Pacs004Version variants are registered in Pacs004Version::ALL")
    }

    /// Returns the official XML namespace URI for this version.
    pub fn namespace(self) -> &'static str {
        Self::ALL
            .iter()
            .find_map(|&(v, _, ns)| (v == self).then_some(ns))
            .expect("all Pacs004Version variants are registered in Pacs004Version::ALL")
    }

    /// Parses an ISO 20022 `pacs.004` XML namespace URI into a [`Pacs004Version`].
    pub fn from_namespace(namespace: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find_map(|&(v, _, ns)| (ns == namespace).then_some(v))
    }

    /// Parses an ISO 20022 `pacs.004` message definition identifier into a [`Pacs004Version`].
    pub fn from_message_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find_map(|&(v, n, _)| (n == name).then_some(v))
    }
}

/// Root ISO 20022 `pacs.004` Payment Return document (`.001.14` and `.001.15`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Pacs004Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "PmtRtr")]
    pub pmt_rtr: PaymentReturnV14,
}

impl Pacs004Document {
    /// Returns the detected `pacs.004` version (defaults to [`Pacs004Version::V15`]).
    pub fn version(&self) -> Pacs004Version {
        self.xmlns
            .as_deref()
            .and_then(Pacs004Version::from_namespace)
            .unwrap_or(Pacs004Version::V15)
    }

    pub fn group_header(&self) -> &ReturnGroupHeader {
        &self.pmt_rtr.grp_hdr
    }

    pub fn transaction_count(&self) -> usize {
        self.pmt_rtr.tx_inf.len()
    }

    pub fn first_transaction(&self) -> Option<&PaymentReturnTransaction> {
        self.pmt_rtr.tx_inf.first()
    }
}

/// `PmtRtr` payload for `pacs.004.001.14`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentReturnV14 {
    #[serde(rename = "GrpHdr")]
    pub grp_hdr: ReturnGroupHeader,
    #[serde(rename = "TxInf", default)]
    pub tx_inf: Vec<PaymentReturnTransaction>,
}

/// Group header for `pacs.004.001.14` (`GroupHeader131` subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnGroupHeader {
    #[serde(rename = "MsgId")]
    pub msg_id: String,
    #[serde(rename = "CreDtTm")]
    pub cre_dt_tm: String,
    #[serde(rename = "NbOfTxs")]
    pub nb_of_txs: String,
    #[serde(rename = "SttlmInf")]
    pub sttlm_inf: SettlementInstruction15,
}

/// Individual payment return transaction (`PaymentTransaction164` subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentReturnTransaction {
    #[serde(rename = "RtrId", default, skip_serializing_if = "Option::is_none")]
    pub rtr_id: Option<String>,
    #[serde(
        rename = "OrgnlGrpInf",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_grp_inf: Option<OriginalGroupInformation>,
    #[serde(rename = "OrgnlEndToEndId")]
    pub orgnl_end_to_end_id: String,
    #[serde(rename = "OrgnlTxId", default, skip_serializing_if = "Option::is_none")]
    pub orgnl_tx_id: Option<String>,
    #[serde(rename = "OrgnlUETR", default, skip_serializing_if = "Option::is_none")]
    pub orgnl_uetr: Option<String>,
    #[serde(rename = "RtrdIntrBkSttlmAmt")]
    pub rtrd_intr_bk_sttlm_amt: ActiveCurrencyAndAmount,
    #[serde(rename = "RtrRsnInf", default, skip_serializing_if = "Vec::is_empty")]
    pub rtr_rsn_inf: Vec<ReturnReasonInformation>,
    #[serde(rename = "DbtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub dbtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "CdtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub cdtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
}

impl PaymentReturnTransaction {
    /// Returns the primary ISO 20022 return reason code or proprietary reason, if present.
    pub fn primary_reason_code(&self) -> Option<&str> {
        self.rtr_rsn_inf
            .first()
            .and_then(|info| info.rsn.cd.as_deref().or(info.rsn.prtry.as_deref()))
    }
}

/// Reference to the original `pacs.008` group header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalGroupInformation {
    #[serde(rename = "OrgnlMsgId")]
    pub orgnl_msg_id: String,
    #[serde(rename = "OrgnlMsgNmId")]
    pub orgnl_msg_nm_id: String,
}

/// Return reason details (`PaymentReturnReason7`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnReasonInformation {
    #[serde(rename = "Rsn")]
    pub rsn: ReturnReasonChoice,
}

/// ISO 20022 return reason code or proprietary text (`ReturnReason5Choice`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnReasonChoice {
    #[serde(rename = "Cd", default, skip_serializing_if = "Option::is_none")]
    pub cd: Option<String>,
    #[serde(rename = "Prtry", default, skip_serializing_if = "Option::is_none")]
    pub prtry: Option<String>,
}
