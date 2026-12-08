use serde::{Deserialize, Serialize};

use crate::pacs008::{
    BranchAndFinancialInstitutionIdentification8, FinancialInstitutionIdentification23,
};

/// Official ISO 20022 `pacs.028.001.07` XML namespace.
pub const PACS_028_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07";

/// Root ISO 20022 `pacs.028.001.07` FI-to-FI Payment Status Request document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Pacs028Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "FIToFIPmtStsReq")]
    pub fito_fi_pmt_sts_req: FIToFIPaymentStatusRequestV07,
}

impl Pacs028Document {
    pub fn group_header(&self) -> &StatusRequestGroupHeader {
        &self.fito_fi_pmt_sts_req.grp_hdr
    }

    pub fn transaction_count(&self) -> usize {
        self.fito_fi_pmt_sts_req.tx_inf.len()
    }

    pub fn first_transaction(&self) -> Option<&StatusRequestTransaction> {
        self.fito_fi_pmt_sts_req.tx_inf.first()
    }

    /// Resolves the debtor agent identification for a status request transaction.
    ///
    /// Checks `TxInf.OrgnlTxRef.DbtrAgt` first, then `TxInf.InstgAgt`, then `GrpHdr.InstgAgt`.
    pub fn resolve_debtor_agent<'a>(
        &'a self,
        tx: &'a StatusRequestTransaction,
    ) -> Option<&'a FinancialInstitutionIdentification23> {
        tx.orgnl_tx_ref
            .as_ref()
            .and_then(|tx_ref| tx_ref.dbtr_agt.as_ref())
            .or(tx.instg_agt.as_ref())
            .or(self.fito_fi_pmt_sts_req.grp_hdr.instg_agt.as_ref())
            .map(|agt| &agt.fin_instn_id)
    }
}

/// `FIToFIPmtStsReq` payload for `pacs.028.001.07`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FIToFIPaymentStatusRequestV07 {
    #[serde(rename = "GrpHdr")]
    pub grp_hdr: StatusRequestGroupHeader,
    #[serde(rename = "OrgnlGrpInf", default, skip_serializing_if = "Vec::is_empty")]
    pub orgnl_grp_inf: Vec<StatusRequestOriginalGroup>,
    #[serde(rename = "TxInf", default, skip_serializing_if = "Vec::is_empty")]
    pub tx_inf: Vec<StatusRequestTransaction>,
}

/// Group header for `pacs.028.001.07` (`GroupHeader109` subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusRequestGroupHeader {
    #[serde(rename = "MsgId")]
    pub msg_id: String,
    #[serde(rename = "CreDtTm")]
    pub cre_dt_tm: String,
    #[serde(rename = "InstgAgt", default, skip_serializing_if = "Option::is_none")]
    pub instg_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "InstdAgt", default, skip_serializing_if = "Option::is_none")]
    pub instd_agt: Option<BranchAndFinancialInstitutionIdentification8>,
}

/// Original group information for `pacs.028.001.07` (`OriginalGroupInformation27`/`33` subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusRequestOriginalGroup {
    #[serde(rename = "OrgnlMsgId")]
    pub orgnl_msg_id: String,
    #[serde(rename = "OrgnlMsgNmId")]
    pub orgnl_msg_nm_id: String,
    #[serde(
        rename = "OrgnlCreDtTm",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_cre_dt_tm: Option<String>,
}

/// Individual payment status request transaction (`PaymentTransaction171` subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusRequestTransaction {
    #[serde(rename = "StsReqId", default, skip_serializing_if = "Option::is_none")]
    pub sts_req_id: Option<String>,
    #[serde(
        rename = "OrgnlGrpInf",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_grp_inf: Option<StatusRequestOriginalGroup>,
    #[serde(
        rename = "OrgnlInstrId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_instr_id: Option<String>,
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
    #[serde(rename = "InstgAgt", default, skip_serializing_if = "Option::is_none")]
    pub instg_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "InstdAgt", default, skip_serializing_if = "Option::is_none")]
    pub instd_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(
        rename = "OrgnlTxRef",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub orgnl_tx_ref: Option<OriginalTransactionReference>,
}

/// Subset of `OriginalTransactionReference47` used to identify payment agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalTransactionReference {
    #[serde(rename = "DbtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub dbtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
    #[serde(rename = "CdtrAgt", default, skip_serializing_if = "Option::is_none")]
    pub cdtr_agt: Option<BranchAndFinancialInstitutionIdentification8>,
}
