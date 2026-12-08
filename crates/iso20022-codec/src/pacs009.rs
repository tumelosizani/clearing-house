use serde::{Deserialize, Serialize};

use crate::pacs008::{
    ActiveCurrencyAndAmount, BranchAndFinancialInstitutionIdentification8, GroupHeader131,
    PaymentIdentification13, RemittanceInformation26,
};

/// Official ISO 20022 `pacs.009.001.13` XML namespace.
pub const PACS_009_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.009.001.13";

/// Root ISO 20022 `pacs.009.001.13` Financial Institution Credit Transfer document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Pacs009Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "FICdtTrf")]
    pub fi_cdt_trf: FinancialInstitutionCreditTransferV13,
}

impl Pacs009Document {
    pub fn group_header(&self) -> &GroupHeader131 {
        &self.fi_cdt_trf.grp_hdr
    }

    pub fn transaction_count(&self) -> usize {
        self.fi_cdt_trf.cdt_trf_tx_inf.len()
    }

    pub fn first_transaction(&self) -> Option<&CreditTransferTransaction79> {
        self.fi_cdt_trf.cdt_trf_tx_inf.first()
    }
}

/// `FICdtTrf` payload for `pacs.009.001.13`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinancialInstitutionCreditTransferV13 {
    #[serde(rename = "GrpHdr")]
    pub grp_hdr: GroupHeader131,
    #[serde(rename = "CdtTrfTxInf", default)]
    pub cdt_trf_tx_inf: Vec<CreditTransferTransaction79>,
}

/// `CreditTransferTransaction79` subset for `pacs.009.001.13`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditTransferTransaction79 {
    #[serde(rename = "PmtId")]
    pub pmt_id: PaymentIdentification13,
    #[serde(rename = "IntrBkSttlmAmt")]
    pub intr_bk_sttlm_amt: ActiveCurrencyAndAmount,
    #[serde(rename = "Dbtr")]
    pub dbtr: BranchAndFinancialInstitutionIdentification8,
    #[serde(rename = "DbtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub dbtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "CdtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub cdtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "Cdtr")]
    pub cdtr: BranchAndFinancialInstitutionIdentification8,
    #[serde(rename = "RmtInf", default, skip_serializing_if = "Option::is_none")]
    pub rmt_inf: Option<RemittanceInformation26>,
}
