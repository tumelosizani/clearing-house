//! XML subset of pacs.002.001.16 used for creditor acknowledgments.

use serde::{Deserialize, Serialize};

use crate::BranchAndFinancialInstitutionIdentification8;

pub const NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.002.001.16";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Document {
    #[serde(rename = "@xmlns")]
    pub namespace: String,
    #[serde(rename = "FIToFIPmtStsRpt")]
    pub report: StatusReport,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StatusReport {
    #[serde(rename = "GrpHdr")]
    pub header: GroupHeader,
    #[serde(rename = "TxInfAndSts")]
    pub transactions: Vec<TransactionStatus>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GroupHeader {
    #[serde(rename = "MsgId")]
    pub message_id: String,
    #[serde(rename = "CreDtTm")]
    pub created_at: String,
    #[serde(rename = "InstgAgt")]
    pub creditor: BranchAndFinancialInstitutionIdentification8,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TransactionStatus {
    #[serde(rename = "OrgnlGrpInf")]
    pub original_group: OriginalGroup,
    #[serde(rename = "OrgnlEndToEndId")]
    pub end_to_end_id: String,
    #[serde(rename = "TxSts")]
    pub status: Decision,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OriginalGroup {
    #[serde(rename = "OrgnlMsgId")]
    pub message_id: String,
    #[serde(rename = "OrgnlMsgNmId")]
    pub message_name: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Decision {
    #[serde(rename = "ACCP")]
    Accept,
    #[serde(rename = "RJCT")]
    Reject,
}
