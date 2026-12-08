use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Official ISO 20022 `pacs.008.001.11` XML namespace.
pub const PACS_008_V11_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.11";

/// Official ISO 20022 `pacs.008.001.13` XML namespace.
pub const PACS_008_V13_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.13";

/// Official ISO 20022 `pacs.008.001.14` XML namespace.
pub const PACS_008_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14";

/// Supported `pacs.008` message versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pacs008Version {
    V11,
    V13,
    V14,
}

impl Pacs008Version {
    /// Metadata registry for all supported `pacs.008` versions: `(version, message_name, namespace)`.
    pub const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::V11, "pacs.008.001.11", PACS_008_V11_NAMESPACE),
        (Self::V13, "pacs.008.001.13", PACS_008_V13_NAMESPACE),
        (Self::V14, "pacs.008.001.14", PACS_008_NAMESPACE),
    ];

    /// Returns the ISO 20022 message definition identifier (e.g. `pacs.008.001.14`).
    pub fn message_name(self) -> &'static str {
        Self::ALL
            .iter()
            .find_map(|&(v, name, _)| (v == self).then_some(name))
            .expect("all Pacs008Version variants are registered in Pacs008Version::ALL")
    }

    /// Returns the official XML namespace URI for this version.
    pub fn namespace(self) -> &'static str {
        Self::ALL
            .iter()
            .find_map(|&(v, _, ns)| (v == self).then_some(ns))
            .expect("all Pacs008Version variants are registered in Pacs008Version::ALL")
    }

    /// Parses an ISO 20022 `pacs.008` XML namespace URI into a [`Pacs008Version`].
    pub fn from_namespace(namespace: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find_map(|&(v, _, ns)| (ns == namespace).then_some(v))
    }

    /// Parses an ISO 20022 `pacs.008` message definition identifier into a [`Pacs008Version`].
    pub fn from_message_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find_map(|&(v, n, _)| (n == name).then_some(v))
    }
}

/// Versioned `pacs.008` document supporting `pacs.008.001.11`, `.13`, and `.14`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pacs008 {
    pub version: Pacs008Version,
    pub document: Pacs008Document,
}

/// Borrowed view over a single `CdtTrfTxInf` entry regardless of `pacs.008` version.
#[derive(Debug, Clone, Copy)]
pub struct Pacs008TransactionRef<'a> {
    pub pmt_id: &'a PaymentIdentification13,
    pub intr_bk_sttlm_amt: &'a ActiveCurrencyAndAmount,
    pub dbtr_agt: &'a BranchAndFinancialInstitutionIdentification8,
    pub cdtr_agt: &'a BranchAndFinancialInstitutionIdentification8,
}

impl Pacs008 {
    /// Returns the detected `pacs.008` version.
    pub const fn version(&self) -> Pacs008Version {
        self.version
    }

    /// Returns the shared `GrpHdr` (`GroupHeader131` / `GroupHeader96`).
    pub fn group_header(&self) -> &GroupHeader131 {
        &self.document.fi_to_fi_cstmr_cdt_trf.grp_hdr
    }

    /// Returns the number of `CdtTrfTxInf` entries in the message.
    pub fn transaction_count(&self) -> usize {
        self.document.fi_to_fi_cstmr_cdt_trf.cdt_trf_tx_inf.len()
    }

    /// Returns the first `CdtTrfTxInf` entry if present.
    pub fn first_transaction(&self) -> Option<Pacs008TransactionRef<'_>> {
        self.document
            .fi_to_fi_cstmr_cdt_trf
            .cdt_trf_tx_inf
            .first()
            .map(|tx| Pacs008TransactionRef {
                pmt_id: &tx.pmt_id,
                intr_bk_sttlm_amt: &tx.intr_bk_sttlm_amt,
                dbtr_agt: &tx.dbtr_agt,
                cdtr_agt: &tx.cdtr_agt,
            })
    }
}

/// Root `<Document>` element for `pacs.008.001.11` (type alias to canonical [`Pacs008Document`]).
pub type Pacs008V11Document = Pacs008Document;
/// `FIToFICustomerCreditTransferV11` (type alias to canonical [`FIToFICustomerCreditTransferV14`]).
pub type FIToFICustomerCreditTransferV11 = FIToFICustomerCreditTransferV14;
/// `GroupHeader96` (`pacs.008.001.11`)
pub type GroupHeader96 = GroupHeader131;
/// `SettlementInstruction11` (`pacs.008.001.11`)
pub type SettlementInstruction11 = SettlementInstruction15;
/// `PartyIdentification135` (`pacs.008.001.11`)
pub type PartyIdentification135 = PartyIdentification272;
/// `BranchAndFinancialInstitutionIdentification6` (`pacs.008.001.11`)
pub type BranchAndFinancialInstitutionIdentification6 =
    BranchAndFinancialInstitutionIdentification8;
/// `FinancialInstitutionIdentification18` (`pacs.008.001.11`)
pub type FinancialInstitutionIdentification18 = FinancialInstitutionIdentification23;

/// Root `<Document>` element for `pacs.008.001.13` (type alias to canonical [`Pacs008Document`]).
pub type Pacs008V13Document = Pacs008Document;
/// `FIToFICustomerCreditTransferV13` (type alias to canonical [`FIToFICustomerCreditTransferV14`]).
pub type FIToFICustomerCreditTransferV13 = FIToFICustomerCreditTransferV14;

/// Root `<Document>` element for `pacs.008.001.14`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Pacs008Document {
    #[serde(rename = "@xmlns", skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "FIToFICstmrCdtTrf")]
    pub fi_to_fi_cstmr_cdt_trf: FIToFICustomerCreditTransferV14,
}

/// `FIToFICustomerCreditTransferV14`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FIToFICustomerCreditTransferV14 {
    #[serde(rename = "GrpHdr")]
    pub grp_hdr: GroupHeader131,
    #[serde(rename = "CdtTrfTxInf")]
    pub cdt_trf_tx_inf: Vec<CreditTransferTransaction73>,
}

/// `GroupHeader131`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupHeader131 {
    #[serde(rename = "MsgId")]
    pub msg_id: String,
    #[serde(rename = "CreDtTm")]
    pub cre_dt_tm: String,
    #[serde(rename = "NbOfTxs")]
    pub nb_of_txs: String,
    #[serde(rename = "TtlIntrBkSttlmAmt", skip_serializing_if = "Option::is_none")]
    pub ttl_intr_bk_sttlm_amt: Option<ActiveCurrencyAndAmount>,
    #[serde(rename = "IntrBkSttlmDt", skip_serializing_if = "Option::is_none")]
    pub intr_bk_sttlm_dt: Option<String>,
    #[serde(rename = "SttlmInf")]
    pub sttlm_inf: SettlementInstruction15,
}

/// `SettlementInstruction15`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementInstruction15 {
    #[serde(rename = "SttlmMtd")]
    pub sttlm_mtd: SettlementMethod1Code,
    #[serde(rename = "ClrSys", skip_serializing_if = "Option::is_none")]
    pub clr_sys: Option<ClearingSystemIdentification3Choice>,
}

/// `SettlementMethod1Code`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementMethod1Code {
    INDA,
    INGA,
    COVE,
    CLRG,
}

/// `ClearingSystemIdentification3Choice`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearingSystemIdentification3Choice {
    #[serde(rename = "Cd", skip_serializing_if = "Option::is_none")]
    pub cd: Option<String>,
    #[serde(rename = "Prtry", skip_serializing_if = "Option::is_none")]
    pub prtry: Option<String>,
}

/// `CreditTransferTransaction58` (`pacs.008.001.11`, alias to canonical [`CreditTransferTransaction73`]).
pub type CreditTransferTransaction58 = CreditTransferTransaction73;
/// `CreditTransferTransaction70` (`pacs.008.001.13`, alias to canonical [`CreditTransferTransaction73`]).
pub type CreditTransferTransaction70 = CreditTransferTransaction73;

/// `CreditTransferTransaction73` (`pacs.008.001.14`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditTransferTransaction73 {
    #[serde(rename = "PmtId")]
    pub pmt_id: PaymentIdentification13,
    #[serde(rename = "IntrBkSttlmAmt")]
    pub intr_bk_sttlm_amt: ActiveCurrencyAndAmount,
    #[serde(rename = "ChrgBr")]
    pub chrg_br: ChargeBearerType1Code,
    #[serde(rename = "Dbtr")]
    pub dbtr: PartyIdentification272,
    #[serde(rename = "DbtrAcct", skip_serializing_if = "Option::is_none")]
    pub dbtr_acct: Option<CashAccount40>,
    #[serde(rename = "DbtrAgt")]
    pub dbtr_agt: BranchAndFinancialInstitutionIdentification8,
    #[serde(rename = "CdtrAgt")]
    pub cdtr_agt: BranchAndFinancialInstitutionIdentification8,
    #[serde(rename = "Cdtr")]
    pub cdtr: PartyIdentification272,
    #[serde(rename = "CdtrAcct", skip_serializing_if = "Option::is_none")]
    pub cdtr_acct: Option<CashAccount40>,
    #[serde(rename = "RmtInf", skip_serializing_if = "Option::is_none")]
    pub rmt_inf: Option<RemittanceInformation26>,
}

/// `PaymentIdentification13`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentIdentification13 {
    #[serde(rename = "InstrId", skip_serializing_if = "Option::is_none")]
    pub instr_id: Option<String>,
    #[serde(rename = "EndToEndId")]
    pub end_to_end_id: String,
    #[serde(rename = "TxId", skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(rename = "UETR", skip_serializing_if = "Option::is_none")]
    pub uetr: Option<String>,
}

/// `ActiveCurrencyAndAmount` (`<IntrBkSttlmAmt Ccy="ZAR">150.00</IntrBkSttlmAmt>`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCurrencyAndAmount {
    #[serde(rename = "@Ccy")]
    pub ccy: String,
    #[serde(rename = "$text", with = "rust_decimal::serde::str")]
    pub value: Decimal,
}

/// `ChargeBearerType1Code`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChargeBearerType1Code {
    DEBT,
    CRED,
    SHAR,
    SLEV,
}

/// `PartyIdentification272`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyIdentification272 {
    #[serde(rename = "Nm", skip_serializing_if = "Option::is_none")]
    pub nm: Option<String>,
}

/// `CashAccount40`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashAccount40 {
    #[serde(rename = "Id", skip_serializing_if = "Option::is_none")]
    pub id: Option<AccountIdentification4Choice>,
    #[serde(rename = "Ccy", skip_serializing_if = "Option::is_none")]
    pub ccy: Option<String>,
    #[serde(rename = "Nm", skip_serializing_if = "Option::is_none")]
    pub nm: Option<String>,
}

/// `AccountIdentification4Choice`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountIdentification4Choice {
    #[serde(rename = "IBAN", skip_serializing_if = "Option::is_none")]
    pub iban: Option<String>,
    #[serde(rename = "Othr", skip_serializing_if = "Option::is_none")]
    pub othr: Option<GenericAccountIdentification1>,
}

/// `GenericAccountIdentification1`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericAccountIdentification1 {
    #[serde(rename = "Id")]
    pub id: String,
}

/// `BranchAndFinancialInstitutionIdentification8`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchAndFinancialInstitutionIdentification8 {
    #[serde(rename = "FinInstnId")]
    pub fin_instn_id: FinancialInstitutionIdentification23,
}

/// `FinancialInstitutionIdentification23`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinancialInstitutionIdentification23 {
    #[serde(rename = "BICFI", skip_serializing_if = "Option::is_none")]
    pub bicfi: Option<String>,
    #[serde(rename = "ClrSysMmbId", skip_serializing_if = "Option::is_none")]
    pub clr_sys_mmb_id: Option<ClearingSystemMemberIdentification2>,
    #[serde(rename = "Nm", skip_serializing_if = "Option::is_none")]
    pub nm: Option<String>,
    #[serde(rename = "Othr", skip_serializing_if = "Option::is_none")]
    pub othr: Option<GenericFinancialIdentification1>,
}

/// `ClearingSystemMemberIdentification2`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearingSystemMemberIdentification2 {
    #[serde(rename = "MmbId")]
    pub mmb_id: String,
}

/// `GenericFinancialIdentification1`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericFinancialIdentification1 {
    #[serde(rename = "Id")]
    pub id: String,
}

/// Resolved agent identifier kind from ISO 20022 `FinInstnId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentIdentifier<'a> {
    Bic(&'a str),
    MemberId(&'a str),
    Other(&'a str),
}

impl FinancialInstitutionIdentification23 {
    /// Returns the primary agent identifier (`BICFI`, `ClrSysMmbId.MmbId`, or `Othr.Id`).
    pub fn agent_identifier(&self) -> Option<AgentIdentifier<'_>> {
        if let Some(bic) = self.bicfi.as_deref() {
            return Some(AgentIdentifier::Bic(bic));
        }
        if let Some(mmb) = self.clr_sys_mmb_id.as_ref() {
            return Some(AgentIdentifier::MemberId(&mmb.mmb_id));
        }
        if let Some(othr) = self.othr.as_ref() {
            return Some(AgentIdentifier::Other(&othr.id));
        }
        None
    }

    /// Returns the raw participant identifier string regardless of whether it came from `BICFI`, `ClrSysMmbId`, or `Othr`.
    pub fn participant_id(&self) -> Option<&str> {
        self.agent_identifier().map(|id| match id {
            AgentIdentifier::Bic(v) | AgentIdentifier::MemberId(v) | AgentIdentifier::Other(v) => v,
        })
    }
}

/// `RemittanceInformation21` (`pacs.008.001.11`, alias to canonical [`RemittanceInformation26`]).
pub type RemittanceInformation21 = RemittanceInformation26;
/// `RemittanceInformation22` (`pacs.008.001.13`, alias to canonical [`RemittanceInformation26`]).
pub type RemittanceInformation22 = RemittanceInformation26;

/// `RemittanceInformation26` (`pacs.008.001.14`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemittanceInformation26 {
    #[serde(rename = "Ustrd", default, skip_serializing_if = "Vec::is_empty")]
    pub ustrd: Vec<String>,
}
