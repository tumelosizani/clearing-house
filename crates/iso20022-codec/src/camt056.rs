use serde::{Deserialize, Serialize};

use crate::pacs004::{OriginalGroupInformation, ReturnReasonChoice};
use crate::pacs008::{
    ActiveCurrencyAndAmount, BranchAndFinancialInstitutionIdentification8, PartyIdentification272,
};

/// Official ISO 20022 `camt.056.001.12` XML namespace.
pub const CAMT_056_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:camt.056.001.12";

/// Root ISO 20022 `camt.056.001.12` FI-to-FI Payment Cancellation Request document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Camt056Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "FIToFIPmtCxlReq")]
    pub fito_fi_pmt_cxl_req: FIToFIPaymentCancellationRequestV12,
}

impl Camt056Document {
    pub fn assignment(&self) -> &CaseAssignment6 {
        &self.fito_fi_pmt_cxl_req.assgnmt
    }

    pub fn first_transaction(&self) -> Option<&PaymentCancellationTransaction> {
        self.fito_fi_pmt_cxl_req
            .undrlyg
            .first()
            .and_then(|u| u.tx_inf.first())
    }

    pub fn transaction_count(&self) -> usize {
        self.fito_fi_pmt_cxl_req
            .undrlyg
            .iter()
            .map(|u| u.tx_inf.len())
            .sum()
    }
}

/// `FIToFIPmtCxlReq` payload for `camt.056.001.12`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FIToFIPaymentCancellationRequestV12 {
    #[serde(rename = "Assgnmt")]
    pub assgnmt: CaseAssignment6,
    #[serde(rename = "Case", default, skip_serializing_if = "Option::is_none")]
    pub case: Option<Case6>,
    #[serde(rename = "Undrlyg", default)]
    pub undrlyg: Vec<UnderlyingTransaction36>,
}

/// `CaseAssignment6` header identifying assigner, assignee, and assignment ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseAssignment6 {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Assgnr")]
    pub assgnr: Party50Choice,
    #[serde(rename = "Assgne")]
    pub assgne: Party50Choice,
    #[serde(rename = "CreDtTm")]
    pub cre_dt_tm: String,
}

/// `Case6` identifying the cancellation investigation case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case6 {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Cretr")]
    pub cretr: Party50Choice,
}

/// `Party50Choice` (`Pty` or `Agt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party50Choice {
    #[serde(rename = "Pty", default, skip_serializing_if = "Option::is_none")]
    pub pty: Option<PartyIdentification272>,
    #[serde(rename = "Agt", default, skip_serializing_if = "Option::is_none")]
    pub agt: Option<BranchAndFinancialInstitutionIdentification8>,
}

/// `UnderlyingTransaction36` wrapper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnderlyingTransaction36 {
    #[serde(rename = "TxInf", default)]
    pub tx_inf: Vec<PaymentCancellationTransaction>,
}

/// `PaymentTransaction172` subset for `camt.056.001.12`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentCancellationTransaction {
    #[serde(rename = "CxlId", default, skip_serializing_if = "Option::is_none")]
    pub cxl_id: Option<String>,
    #[serde(rename = "Case", default, skip_serializing_if = "Option::is_none")]
    pub case: Option<Case6>,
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
    #[serde(rename = "OrgnlTxId", default, skip_serializing_if = "Option::is_none")]
    pub orgnl_tx_id: Option<String>,
    #[serde(rename = "OrgnlUETR", default, skip_serializing_if = "Option::is_none")]
    pub orgnl_uetr: Option<String>,
    #[serde(
        rename = "OrgnlIntrBkSttlmAmt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_intr_bk_sttlm_amt: Option<ActiveCurrencyAndAmount>,
    #[serde(rename = "Assgnr", default, skip_serializing_if = "Option::is_none")]
    pub assgnr: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "Assgne", default, skip_serializing_if = "Option::is_none")]
    pub assgne: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "CxlRsnInf", default, skip_serializing_if = "Vec::is_empty")]
    pub cxl_rsn_inf: Vec<PaymentCancellationReason6>,
}

impl PaymentCancellationTransaction {
    pub fn primary_reason_code(&self) -> Option<&str> {
        self.cxl_rsn_inf.first().and_then(|info| {
            info.rsn
                .as_ref()
                .and_then(|r| r.cd.as_deref().or(r.prtry.as_deref()))
        })
    }
}

/// `PaymentCancellationReason6` subset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentCancellationReason6 {
    #[serde(rename = "Rsn", default, skip_serializing_if = "Option::is_none")]
    pub rsn: Option<ReturnReasonChoice>,
    #[serde(rename = "AddtlInf", default, skip_serializing_if = "Vec::is_empty")]
    pub addtl_inf: Vec<String>,
}
