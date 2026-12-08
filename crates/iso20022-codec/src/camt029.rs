use serde::{Deserialize, Serialize};

use crate::camt056::{Case6, CaseAssignment6};
use crate::pacs004::{OriginalGroupInformation, ReturnReasonChoice};

/// Official ISO 20022 `camt.029.001.14` XML namespace.
pub const CAMT_029_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:camt.029.001.14";

/// Root ISO 20022 `camt.029.001.14` Resolution of Investigation document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Camt029Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "RsltnOfInvstgtn")]
    pub rsltn_of_invstgtn: ResolutionOfInvestigationV14,
}

impl Camt029Document {
    pub fn assignment(&self) -> &CaseAssignment6 {
        &self.rsltn_of_invstgtn.assgnmt
    }

    pub fn confirmation(&self) -> Option<&str> {
        self.rsltn_of_invstgtn.sts.conf.as_deref()
    }

    pub fn case_id(&self) -> Option<&str> {
        self.rsltn_of_invstgtn
            .rslvd_case
            .as_ref()
            .map(|c| c.id.as_str())
    }
}

/// `RsltnOfInvstgtn` payload for `camt.029.001.14`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionOfInvestigationV14 {
    #[serde(rename = "Assgnmt")]
    pub assgnmt: CaseAssignment6,
    #[serde(rename = "RslvdCase", default, skip_serializing_if = "Option::is_none")]
    pub rslvd_case: Option<Case6>,
    #[serde(rename = "Sts")]
    pub sts: InvestigationStatus6Choice,
    #[serde(rename = "CxlDtls", default, skip_serializing_if = "Vec::is_empty")]
    pub cxl_dtls: Vec<UnderlyingTransaction35>,
}

/// `InvestigationStatus6Choice` (`Conf` e.g. `CNCL`, `RJCR`, `PDCR`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigationStatus6Choice {
    #[serde(rename = "Conf", default, skip_serializing_if = "Option::is_none")]
    pub conf: Option<String>,
}

/// `UnderlyingTransaction35` subset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnderlyingTransaction35 {
    #[serde(rename = "TxInfAndSts", default, skip_serializing_if = "Vec::is_empty")]
    pub tx_inf_and_sts: Vec<CancellationTransactionStatus>,
}

/// `PaymentTransaction170` subset for `camt.029.001.14`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancellationTransactionStatus {
    #[serde(rename = "CxlStsId", default, skip_serializing_if = "Option::is_none")]
    pub cxl_sts_id: Option<String>,
    #[serde(
        rename = "OrgnlGrpInf",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_grp_inf: Option<OriginalGroupInformation>,
    #[serde(
        rename = "OrgnlEndToEndId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_end_to_end_id: Option<String>,
    #[serde(rename = "TxCxlSts", default, skip_serializing_if = "Option::is_none")]
    pub tx_cxl_sts: Option<String>,
    #[serde(
        rename = "CxlStsRsnInf",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub cxl_sts_rsn_inf: Vec<CancellationStatusReason>,
}

/// `CancellationStatusReason4` subset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancellationStatusReason {
    #[serde(rename = "Rsn", default, skip_serializing_if = "Option::is_none")]
    pub rsn: Option<ReturnReasonChoice>,
}
