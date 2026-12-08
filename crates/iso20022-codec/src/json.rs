use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::camt029::{
    CAMT_029_NAMESPACE, Camt029Document, CancellationStatusReason, CancellationTransactionStatus,
    InvestigationStatus6Choice, ResolutionOfInvestigationV14, UnderlyingTransaction35,
};
use crate::camt056::{
    CAMT_056_NAMESPACE, Camt056Document, Case6, CaseAssignment6,
    FIToFIPaymentCancellationRequestV12, Party50Choice, PaymentCancellationReason6,
    PaymentCancellationTransaction, UnderlyingTransaction36,
};
use crate::pacs004::{
    OriginalGroupInformation, Pacs004Document, Pacs004Version, PaymentReturnTransaction,
    PaymentReturnV14, ReturnGroupHeader, ReturnReasonChoice, ReturnReasonInformation,
};
use crate::pacs008::{
    ActiveCurrencyAndAmount, BranchAndFinancialInstitutionIdentification8, ChargeBearerType1Code,
    ClearingSystemIdentification3Choice, ClearingSystemMemberIdentification2,
    CreditTransferTransaction73, FIToFICustomerCreditTransferV14,
    FinancialInstitutionIdentification23, GenericFinancialIdentification1, GroupHeader131,
    PACS_008_NAMESPACE, Pacs008, Pacs008Document, Pacs008Version, PartyIdentification272,
    PaymentIdentification13, RemittanceInformation26, SettlementInstruction15,
    SettlementMethod1Code,
};
use crate::pacs009::{
    CreditTransferTransaction79, FinancialInstitutionCreditTransferV13, PACS_009_NAMESPACE,
    Pacs009Document,
};
use crate::pacs028::{
    FIToFIPaymentStatusRequestV07, OriginalTransactionReference, PACS_028_NAMESPACE,
    Pacs028Document, StatusRequestGroupHeader, StatusRequestOriginalGroup,
    StatusRequestTransaction,
};
use crate::{CodecError, Pacs002, TransactionStatus};

/// Idiomatic camelCase JSON representation of an ISO 20022 `pacs.008` credit transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacs008Json {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_version: Option<String>,
    pub group_header: GroupHeaderJson,
    pub credit_transfer_transaction: Vec<CreditTransferTransactionJson>,
}

/// CamelCase JSON representation of `GroupHeader131`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupHeaderJson {
    pub message_identification: String,
    pub creation_date_time: String,
    pub number_of_transactions: String,
    pub settlement_method: SettlementMethod1Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearing_system: Option<String>,
}

/// CamelCase JSON representation of `CreditTransferTransaction73`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditTransferTransactionJson {
    pub payment_identification: PaymentIdentificationJson,
    pub settlement_amount: AmountJson,
    pub charge_bearer: ChargeBearerType1Code,
    pub debtor: PartyJson,
    pub debtor_agent: AgentJson,
    pub creditor_agent: AgentJson,
    pub creditor: PartyJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remittance_information: Option<RemittanceInformationJson>,
}

/// CamelCase JSON representation of `PaymentIdentification13`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentIdentificationJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instruction_identification: Option<String>,
    pub end_to_end_identification: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_identification: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uetr: Option<String>,
}

/// CamelCase JSON representation of `ActiveCurrencyAndAmount`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmountJson {
    #[serde(with = "rust_decimal::serde::str")]
    pub amount: Decimal,
    pub currency: String,
}

/// CamelCase JSON representation of `PartyIdentification272`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartyJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// CamelCase JSON representation of `BranchAndFinancialInstitutionIdentification8`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bicfi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearing_system_member_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// CamelCase JSON representation of `RemittanceInformation26`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceInformationJson {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unstructured: Vec<String>,
}

/// Idiomatic camelCase JSON representation of an ISO 20022 `pacs.002` status report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacs002Json {
    pub group_header: StatusGroupHeaderJson,
    pub transaction_information: StatusTransactionInfoJson,
}

/// CamelCase JSON status report header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusGroupHeaderJson {
    pub message_identification: String,
}

/// CamelCase JSON status report transaction details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusTransactionInfoJson {
    pub original_end_to_end_identification: String,
    pub transaction_status: TransactionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_reason_code: Option<String>,
}

fn group_header_to_iso(gh: GroupHeaderJson) -> GroupHeader131 {
    let clr_sys = gh
        .clearing_system
        .map(|prtry| ClearingSystemIdentification3Choice {
            cd: None,
            prtry: Some(prtry),
        });

    GroupHeader131 {
        msg_id: gh.message_identification,
        cre_dt_tm: gh.creation_date_time,
        nb_of_txs: gh.number_of_transactions,
        ttl_intr_bk_sttlm_amt: None,
        intr_bk_sttlm_dt: None,
        sttlm_inf: SettlementInstruction15 {
            sttlm_mtd: gh.settlement_method,
            clr_sys,
        },
    }
}

fn group_header_from_iso(gh: GroupHeader131) -> GroupHeaderJson {
    let clearing_system = gh.sttlm_inf.clr_sys.and_then(|c| c.prtry.or(c.cd));
    GroupHeaderJson {
        message_identification: gh.msg_id,
        creation_date_time: gh.cre_dt_tm,
        number_of_transactions: gh.nb_of_txs,
        settlement_method: gh.sttlm_inf.sttlm_mtd,
        clearing_system,
    }
}

fn tx_to_v14(tx: CreditTransferTransactionJson) -> CreditTransferTransaction73 {
    CreditTransferTransaction73 {
        pmt_id: PaymentIdentification13 {
            instr_id: tx.payment_identification.instruction_identification,
            end_to_end_id: tx.payment_identification.end_to_end_identification,
            tx_id: tx.payment_identification.transaction_identification,
            uetr: tx.payment_identification.uetr,
        },
        intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
            ccy: tx.settlement_amount.currency,
            value: tx.settlement_amount.amount,
        },
        chrg_br: tx.charge_bearer,
        dbtr: PartyIdentification272 { nm: tx.debtor.name },
        dbtr_acct: None,
        dbtr_agt: agent_to_iso(tx.debtor_agent),
        cdtr_agt: agent_to_iso(tx.creditor_agent),
        cdtr: PartyIdentification272 {
            nm: tx.creditor.name,
        },
        cdtr_acct: None,
        rmt_inf: tx.remittance_information.map(|r| RemittanceInformation26 {
            ustrd: r.unstructured,
        }),
    }
}

fn tx_from_v14(tx: CreditTransferTransaction73) -> CreditTransferTransactionJson {
    CreditTransferTransactionJson {
        payment_identification: PaymentIdentificationJson {
            instruction_identification: tx.pmt_id.instr_id,
            end_to_end_identification: tx.pmt_id.end_to_end_id,
            transaction_identification: tx.pmt_id.tx_id,
            uetr: tx.pmt_id.uetr,
        },
        settlement_amount: AmountJson {
            amount: tx.intr_bk_sttlm_amt.value,
            currency: tx.intr_bk_sttlm_amt.ccy,
        },
        charge_bearer: tx.chrg_br,
        debtor: PartyJson { name: tx.dbtr.nm },
        debtor_agent: agent_from_iso(tx.dbtr_agt),
        creditor_agent: agent_from_iso(tx.cdtr_agt),
        creditor: PartyJson { name: tx.cdtr.nm },
        remittance_information: tx.rmt_inf.map(|r| RemittanceInformationJson {
            unstructured: r.ustrd,
        }),
    }
}

impl From<Pacs008Json> for Pacs008Document {
    fn from(json: Pacs008Json) -> Self {
        Pacs008Document {
            xmlns: Some(PACS_008_NAMESPACE.to_string()),
            fi_to_fi_cstmr_cdt_trf: FIToFICustomerCreditTransferV14 {
                grp_hdr: group_header_to_iso(json.group_header),
                cdt_trf_tx_inf: json
                    .credit_transfer_transaction
                    .into_iter()
                    .map(tx_to_v14)
                    .collect(),
            },
        }
    }
}

impl TryFrom<Pacs008Json> for Pacs008 {
    type Error = CodecError;

    fn try_from(json: Pacs008Json) -> Result<Self, Self::Error> {
        let version = match json.message_version.as_deref() {
            Some(v) => Pacs008Version::from_message_name(v)
                .ok_or_else(|| CodecError::UnsupportedVersion(v.to_string()))?,
            None => Pacs008Version::V14,
        };

        let mut document = Pacs008Document::from(json);
        document.xmlns = Some(version.namespace().to_string());
        Ok(Pacs008 { version, document })
    }
}

impl From<Pacs008Document> for Pacs008Json {
    fn from(doc: Pacs008Document) -> Self {
        let trf = doc.fi_to_fi_cstmr_cdt_trf;
        let credit_transfer_transaction = trf.cdt_trf_tx_inf.into_iter().map(tx_from_v14).collect();

        Pacs008Json {
            message_version: None,
            group_header: group_header_from_iso(trf.grp_hdr),
            credit_transfer_transaction,
        }
    }
}

impl From<Pacs008> for Pacs008Json {
    fn from(doc: Pacs008) -> Self {
        let mut json = Pacs008Json::from(doc.document);
        json.message_version = Some(doc.version.message_name().to_string());
        json
    }
}

impl From<&Pacs002> for Pacs002Json {
    fn from(report: &Pacs002) -> Self {
        Self {
            group_header: StatusGroupHeaderJson {
                message_identification: report.msg_id.clone(),
            },
            transaction_information: StatusTransactionInfoJson {
                original_end_to_end_identification: report.original_end_to_end_id.clone(),
                transaction_status: report.status,
                status_reason_code: report.reason_code.clone(),
            },
        }
    }
}

impl From<Pacs002Json> for Pacs002 {
    fn from(json: Pacs002Json) -> Self {
        Self {
            msg_id: json.group_header.message_identification,
            original_end_to_end_id: json
                .transaction_information
                .original_end_to_end_identification,
            status: json.transaction_information.transaction_status,
            reason_code: json.transaction_information.status_reason_code,
        }
    }
}

/// Idiomatic camelCase JSON representation of an ISO 20022 `pacs.004` payment return.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacs004Json {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_version: Option<String>,
    pub group_header: ReturnGroupHeaderJson,
    pub transaction_information: Vec<PaymentReturnTransactionJson>,
}

/// CamelCase JSON representation of `ReturnGroupHeader`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnGroupHeaderJson {
    pub message_identification: String,
    pub creation_date_time: String,
    pub number_of_transactions: String,
    pub settlement_method: SettlementMethod1Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearing_system: Option<String>,
}

/// CamelCase JSON representation of `PaymentReturnTransaction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentReturnTransactionJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_group_information: Option<OriginalGroupJson>,
    pub original_end_to_end_identification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_transaction_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_uetr: Option<String>,
    pub returned_interbank_settlement_amount: AmountJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub return_reason_information: Vec<ReturnReasonJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debtor_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creditor_agent: Option<AgentJson>,
}

/// CamelCase JSON representation of `OriginalGroupInformation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginalGroupJson {
    pub original_message_identification: String,
    pub original_message_name_identification: String,
}

/// CamelCase JSON representation of `ReturnReasonInformation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnReasonJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proprietary: Option<String>,
}

fn agent_to_iso(agent: AgentJson) -> BranchAndFinancialInstitutionIdentification8 {
    BranchAndFinancialInstitutionIdentification8 {
        fin_instn_id: FinancialInstitutionIdentification23 {
            bicfi: agent.bicfi,
            clr_sys_mmb_id: agent
                .clearing_system_member_id
                .map(|mmb_id| ClearingSystemMemberIdentification2 { mmb_id }),
            nm: agent.name,
            othr: agent
                .other_id
                .map(|id| GenericFinancialIdentification1 { id }),
        },
    }
}

fn agent_from_iso(agent: BranchAndFinancialInstitutionIdentification8) -> AgentJson {
    AgentJson {
        bicfi: agent.fin_instn_id.bicfi,
        clearing_system_member_id: agent.fin_instn_id.clr_sys_mmb_id.map(|m| m.mmb_id),
        other_id: agent.fin_instn_id.othr.map(|o| o.id),
        name: agent.fin_instn_id.nm,
    }
}

impl From<Pacs004Json> for Pacs004Document {
    fn from(json: Pacs004Json) -> Self {
        let version = json
            .message_version
            .as_deref()
            .and_then(Pacs004Version::from_message_name)
            .unwrap_or(Pacs004Version::V15);
        let gh = json.group_header;
        let clr_sys = gh
            .clearing_system
            .map(|prtry| ClearingSystemIdentification3Choice {
                cd: None,
                prtry: Some(prtry),
            });

        let tx_inf = json
            .transaction_information
            .into_iter()
            .map(|tx| PaymentReturnTransaction {
                rtr_id: tx.return_identification,
                orgnl_grp_inf: tx
                    .original_group_information
                    .map(|g| OriginalGroupInformation {
                        orgnl_msg_id: g.original_message_identification,
                        orgnl_msg_nm_id: g.original_message_name_identification,
                    }),
                orgnl_end_to_end_id: tx.original_end_to_end_identification,
                orgnl_tx_id: tx.original_transaction_identification,
                orgnl_uetr: tx.original_uetr,
                rtrd_intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
                    ccy: tx.returned_interbank_settlement_amount.currency,
                    value: tx.returned_interbank_settlement_amount.amount,
                },
                rtr_rsn_inf: tx
                    .return_reason_information
                    .into_iter()
                    .map(|r| ReturnReasonInformation {
                        rsn: ReturnReasonChoice {
                            cd: r.code,
                            prtry: r.proprietary,
                        },
                    })
                    .collect(),
                dbtr_agt: tx.debtor_agent.map(agent_to_iso),
                cdtr_agt: tx.creditor_agent.map(agent_to_iso),
            })
            .collect();

        Pacs004Document {
            xmlns: Some(version.namespace().to_string()),
            pmt_rtr: PaymentReturnV14 {
                grp_hdr: ReturnGroupHeader {
                    msg_id: gh.message_identification,
                    cre_dt_tm: gh.creation_date_time,
                    nb_of_txs: gh.number_of_transactions,
                    sttlm_inf: SettlementInstruction15 {
                        sttlm_mtd: gh.settlement_method,
                        clr_sys,
                    },
                },
                tx_inf,
            },
        }
    }
}

impl From<Pacs004Document> for Pacs004Json {
    fn from(doc: Pacs004Document) -> Self {
        let message_version = Some(doc.version().message_name().to_string());
        let rtr = doc.pmt_rtr;
        let clearing_system = rtr.grp_hdr.sttlm_inf.clr_sys.and_then(|c| c.prtry.or(c.cd));

        let transaction_information = rtr
            .tx_inf
            .into_iter()
            .map(|tx| PaymentReturnTransactionJson {
                return_identification: tx.rtr_id,
                original_group_information: tx.orgnl_grp_inf.map(|g| OriginalGroupJson {
                    original_message_identification: g.orgnl_msg_id,
                    original_message_name_identification: g.orgnl_msg_nm_id,
                }),
                original_end_to_end_identification: tx.orgnl_end_to_end_id,
                original_transaction_identification: tx.orgnl_tx_id,
                original_uetr: tx.orgnl_uetr,
                returned_interbank_settlement_amount: AmountJson {
                    amount: tx.rtrd_intr_bk_sttlm_amt.value,
                    currency: tx.rtrd_intr_bk_sttlm_amt.ccy,
                },
                return_reason_information: tx
                    .rtr_rsn_inf
                    .into_iter()
                    .map(|r| ReturnReasonJson {
                        code: r.rsn.cd,
                        proprietary: r.rsn.prtry,
                    })
                    .collect(),
                debtor_agent: tx.dbtr_agt.map(agent_from_iso),
                creditor_agent: tx.cdtr_agt.map(agent_from_iso),
            })
            .collect();

        Pacs004Json {
            message_version,
            group_header: ReturnGroupHeaderJson {
                message_identification: rtr.grp_hdr.msg_id,
                creation_date_time: rtr.grp_hdr.cre_dt_tm,
                number_of_transactions: rtr.grp_hdr.nb_of_txs,
                settlement_method: rtr.grp_hdr.sttlm_inf.sttlm_mtd,
                clearing_system,
            },
            transaction_information,
        }
    }
}

/// Idiomatic camelCase JSON representation of an ISO 20022 `pacs.028` payment status request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacs028Json {
    pub group_header: StatusRequestGroupHeaderJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub original_group_information: Vec<StatusRequestOriginalGroupJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transaction_information: Vec<StatusRequestTransactionJson>,
}

/// CamelCase JSON representation of `StatusRequestGroupHeader`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusRequestGroupHeaderJson {
    pub message_identification: String,
    pub creation_date_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructing_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructed_agent: Option<AgentJson>,
}

/// CamelCase JSON representation of `StatusRequestOriginalGroup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusRequestOriginalGroupJson {
    pub original_message_identification: String,
    pub original_message_name_identification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_creation_date_time: Option<String>,
}

/// CamelCase JSON representation of `StatusRequestTransaction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusRequestTransactionJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_request_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_group_information: Option<StatusRequestOriginalGroupJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_instruction_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_end_to_end_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_transaction_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_uetr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructing_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructed_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_transaction_reference: Option<OriginalTransactionReferenceJson>,
}

/// CamelCase JSON representation of `OriginalTransactionReference`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginalTransactionReferenceJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debtor_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creditor_agent: Option<AgentJson>,
}

fn status_req_org_grp_to_iso(g: StatusRequestOriginalGroupJson) -> StatusRequestOriginalGroup {
    StatusRequestOriginalGroup {
        orgnl_msg_id: g.original_message_identification,
        orgnl_msg_nm_id: g.original_message_name_identification,
        orgnl_cre_dt_tm: g.original_creation_date_time,
    }
}

fn status_req_org_grp_from_iso(g: StatusRequestOriginalGroup) -> StatusRequestOriginalGroupJson {
    StatusRequestOriginalGroupJson {
        original_message_identification: g.orgnl_msg_id,
        original_message_name_identification: g.orgnl_msg_nm_id,
        original_creation_date_time: g.orgnl_cre_dt_tm,
    }
}

impl From<Pacs028Json> for Pacs028Document {
    fn from(json: Pacs028Json) -> Self {
        let gh = json.group_header;
        Pacs028Document {
            xmlns: Some(PACS_028_NAMESPACE.to_string()),
            fito_fi_pmt_sts_req: FIToFIPaymentStatusRequestV07 {
                grp_hdr: StatusRequestGroupHeader {
                    msg_id: gh.message_identification,
                    cre_dt_tm: gh.creation_date_time,
                    instg_agt: gh.instructing_agent.map(agent_to_iso),
                    instd_agt: gh.instructed_agent.map(agent_to_iso),
                },
                orgnl_grp_inf: json
                    .original_group_information
                    .into_iter()
                    .map(status_req_org_grp_to_iso)
                    .collect(),
                tx_inf: json
                    .transaction_information
                    .into_iter()
                    .map(|tx| StatusRequestTransaction {
                        sts_req_id: tx.status_request_identification,
                        orgnl_grp_inf: tx.original_group_information.map(status_req_org_grp_to_iso),
                        orgnl_instr_id: tx.original_instruction_identification,
                        orgnl_end_to_end_id: tx.original_end_to_end_identification,
                        orgnl_tx_id: tx.original_transaction_identification,
                        orgnl_uetr: tx.original_uetr,
                        instg_agt: tx.instructing_agent.map(agent_to_iso),
                        instd_agt: tx.instructed_agent.map(agent_to_iso),
                        orgnl_tx_ref: tx.original_transaction_reference.map(|r| {
                            OriginalTransactionReference {
                                dbtr_agt: r.debtor_agent.map(agent_to_iso),
                                cdtr_agt: r.creditor_agent.map(agent_to_iso),
                            }
                        }),
                    })
                    .collect(),
            },
        }
    }
}

impl From<Pacs028Document> for Pacs028Json {
    fn from(doc: Pacs028Document) -> Self {
        let req = doc.fito_fi_pmt_sts_req;
        Pacs028Json {
            group_header: StatusRequestGroupHeaderJson {
                message_identification: req.grp_hdr.msg_id,
                creation_date_time: req.grp_hdr.cre_dt_tm,
                instructing_agent: req.grp_hdr.instg_agt.map(agent_from_iso),
                instructed_agent: req.grp_hdr.instd_agt.map(agent_from_iso),
            },
            original_group_information: req
                .orgnl_grp_inf
                .into_iter()
                .map(status_req_org_grp_from_iso)
                .collect(),
            transaction_information: req
                .tx_inf
                .into_iter()
                .map(|tx| StatusRequestTransactionJson {
                    status_request_identification: tx.sts_req_id,
                    original_group_information: tx.orgnl_grp_inf.map(status_req_org_grp_from_iso),
                    original_instruction_identification: tx.orgnl_instr_id,
                    original_end_to_end_identification: tx.orgnl_end_to_end_id,
                    original_transaction_identification: tx.orgnl_tx_id,
                    original_uetr: tx.orgnl_uetr,
                    instructing_agent: tx.instg_agt.map(agent_from_iso),
                    instructed_agent: tx.instd_agt.map(agent_from_iso),
                    original_transaction_reference: tx.orgnl_tx_ref.map(|r| {
                        OriginalTransactionReferenceJson {
                            debtor_agent: r.dbtr_agt.map(agent_from_iso),
                            creditor_agent: r.cdtr_agt.map(agent_from_iso),
                        }
                    }),
                })
                .collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// camt.056 / camt.029 / pacs.009 camelCase JSON DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartyChoiceJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<PartyJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseAssignmentJson {
    pub identification: String,
    pub assigner: PartyChoiceJson,
    pub assignee: PartyChoiceJson,
    pub creation_date_time: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseJson {
    pub identification: String,
    pub creator: PartyChoiceJson,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camt056Json {
    pub assignment: CaseAssignmentJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<CaseJson>,
    pub underlying: Vec<UnderlyingCancellationJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnderlyingCancellationJson {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transaction_information: Vec<CancellationTransactionJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancellationTransactionJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellation_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<CaseJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_group_information: Option<OriginalGroupJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_end_to_end_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_transaction_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_uetr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_interbank_settlement_amount: Option<AmountJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigner: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cancellation_reason_information: Vec<CancellationReasonJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancellationReasonJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ReturnReasonJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_information: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camt029Json {
    pub assignment: CaseAssignmentJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_case: Option<CaseJson>,
    pub status: InvestigationStatusJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cancellation_details: Vec<UnderlyingResolutionJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvestigationStatusJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnderlyingResolutionJson {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transaction_information_and_status: Vec<CancellationTxStatusJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancellationTxStatusJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellation_status_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_group_information: Option<OriginalGroupJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_end_to_end_identification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transaction_cancellation_status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cancellation_status_reason_information: Vec<ReturnReasonJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacs009Json {
    pub group_header: GroupHeaderJson,
    pub credit_transfer_transaction: Vec<FiCreditTransferTransactionJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiCreditTransferTransactionJson {
    pub payment_identification: PaymentIdentificationJson,
    pub settlement_amount: AmountJson,
    pub debtor: AgentJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debtor_agent: Option<AgentJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creditor_agent: Option<AgentJson>,
    pub creditor: AgentJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remittance_information: Option<RemittanceInformationJson>,
}

fn party_choice_to_iso(p: PartyChoiceJson) -> Party50Choice {
    Party50Choice {
        pty: p.party.map(|pty| PartyIdentification272 { nm: pty.name }),
        agt: p.agent.map(agent_to_iso),
    }
}

fn party_choice_from_iso(p: Party50Choice) -> PartyChoiceJson {
    PartyChoiceJson {
        party: p.pty.map(|pty| PartyJson { name: pty.nm }),
        agent: p.agt.map(agent_from_iso),
    }
}

fn assignment_to_iso(a: CaseAssignmentJson) -> CaseAssignment6 {
    CaseAssignment6 {
        id: a.identification,
        assgnr: party_choice_to_iso(a.assigner),
        assgne: party_choice_to_iso(a.assignee),
        cre_dt_tm: a.creation_date_time,
    }
}

fn assignment_from_iso(a: CaseAssignment6) -> CaseAssignmentJson {
    CaseAssignmentJson {
        identification: a.id,
        assigner: party_choice_from_iso(a.assgnr),
        assignee: party_choice_from_iso(a.assgne),
        creation_date_time: a.cre_dt_tm,
    }
}

fn case_to_iso(c: CaseJson) -> Case6 {
    Case6 {
        id: c.identification,
        cretr: party_choice_to_iso(c.creator),
    }
}

fn case_from_iso(c: Case6) -> CaseJson {
    CaseJson {
        identification: c.id,
        creator: party_choice_from_iso(c.cretr),
    }
}

impl From<Camt056Json> for Camt056Document {
    fn from(json: Camt056Json) -> Self {
        Camt056Document {
            xmlns: Some(CAMT_056_NAMESPACE.to_string()),
            fito_fi_pmt_cxl_req: FIToFIPaymentCancellationRequestV12 {
                assgnmt: assignment_to_iso(json.assignment),
                case: json.case.map(case_to_iso),
                undrlyg: json
                    .underlying
                    .into_iter()
                    .map(|u| UnderlyingTransaction36 {
                        tx_inf: u
                            .transaction_information
                            .into_iter()
                            .map(|tx| PaymentCancellationTransaction {
                                cxl_id: tx.cancellation_identification,
                                case: tx.case.map(case_to_iso),
                                orgnl_grp_inf: tx.original_group_information.map(|g| {
                                    OriginalGroupInformation {
                                        orgnl_msg_id: g.original_message_identification,
                                        orgnl_msg_nm_id: g.original_message_name_identification,
                                    }
                                }),
                                orgnl_end_to_end_id: tx.original_end_to_end_identification,
                                orgnl_tx_id: tx.original_transaction_identification,
                                orgnl_uetr: tx.original_uetr,
                                orgnl_intr_bk_sttlm_amt: tx
                                    .original_interbank_settlement_amount
                                    .map(|a| ActiveCurrencyAndAmount {
                                        ccy: a.currency,
                                        value: a.amount,
                                    }),
                                assgnr: tx.assigner.map(agent_to_iso),
                                assgne: tx.assignee.map(agent_to_iso),
                                cxl_rsn_inf: tx
                                    .cancellation_reason_information
                                    .into_iter()
                                    .map(|r| PaymentCancellationReason6 {
                                        rsn: r.reason.map(|rc| ReturnReasonChoice {
                                            cd: rc.code,
                                            prtry: rc.proprietary,
                                        }),
                                        addtl_inf: r.additional_information,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    })
                    .collect(),
            },
        }
    }
}

impl From<Camt056Document> for Camt056Json {
    fn from(doc: Camt056Document) -> Self {
        let req = doc.fito_fi_pmt_cxl_req;
        Camt056Json {
            assignment: assignment_from_iso(req.assgnmt),
            case: req.case.map(case_from_iso),
            underlying: req
                .undrlyg
                .into_iter()
                .map(|u| UnderlyingCancellationJson {
                    transaction_information: u
                        .tx_inf
                        .into_iter()
                        .map(|tx| CancellationTransactionJson {
                            cancellation_identification: tx.cxl_id,
                            case: tx.case.map(case_from_iso),
                            original_group_information: tx.orgnl_grp_inf.map(|g| {
                                OriginalGroupJson {
                                    original_message_identification: g.orgnl_msg_id,
                                    original_message_name_identification: g.orgnl_msg_nm_id,
                                }
                            }),
                            original_end_to_end_identification: tx.orgnl_end_to_end_id,
                            original_transaction_identification: tx.orgnl_tx_id,
                            original_uetr: tx.orgnl_uetr,
                            original_interbank_settlement_amount: tx.orgnl_intr_bk_sttlm_amt.map(
                                |a| AmountJson {
                                    amount: a.value,
                                    currency: a.ccy,
                                },
                            ),
                            assigner: tx.assgnr.map(agent_from_iso),
                            assignee: tx.assgne.map(agent_from_iso),
                            cancellation_reason_information: tx
                                .cxl_rsn_inf
                                .into_iter()
                                .map(|r| CancellationReasonJson {
                                    reason: r.rsn.map(|rc| ReturnReasonJson {
                                        code: rc.cd,
                                        proprietary: rc.prtry,
                                    }),
                                    additional_information: r.addtl_inf,
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

impl From<Camt029Json> for Camt029Document {
    fn from(json: Camt029Json) -> Self {
        Camt029Document {
            xmlns: Some(CAMT_029_NAMESPACE.to_string()),
            rsltn_of_invstgtn: ResolutionOfInvestigationV14 {
                assgnmt: assignment_to_iso(json.assignment),
                rslvd_case: json.resolved_case.map(case_to_iso),
                sts: InvestigationStatus6Choice {
                    conf: json.status.confirmation,
                },
                cxl_dtls: json
                    .cancellation_details
                    .into_iter()
                    .map(|d| UnderlyingTransaction35 {
                        tx_inf_and_sts: d
                            .transaction_information_and_status
                            .into_iter()
                            .map(|tx| CancellationTransactionStatus {
                                cxl_sts_id: tx.cancellation_status_identification,
                                orgnl_grp_inf: tx.original_group_information.map(|g| {
                                    OriginalGroupInformation {
                                        orgnl_msg_id: g.original_message_identification,
                                        orgnl_msg_nm_id: g.original_message_name_identification,
                                    }
                                }),
                                orgnl_end_to_end_id: tx.original_end_to_end_identification,
                                tx_cxl_sts: tx.transaction_cancellation_status,
                                cxl_sts_rsn_inf: tx
                                    .cancellation_status_reason_information
                                    .into_iter()
                                    .map(|r| CancellationStatusReason {
                                        rsn: Some(ReturnReasonChoice {
                                            cd: r.code,
                                            prtry: r.proprietary,
                                        }),
                                    })
                                    .collect(),
                            })
                            .collect(),
                    })
                    .collect(),
            },
        }
    }
}

impl From<Camt029Document> for Camt029Json {
    fn from(doc: Camt029Document) -> Self {
        let res = doc.rsltn_of_invstgtn;
        Camt029Json {
            assignment: assignment_from_iso(res.assgnmt),
            resolved_case: res.rslvd_case.map(case_from_iso),
            status: InvestigationStatusJson {
                confirmation: res.sts.conf,
            },
            cancellation_details: res
                .cxl_dtls
                .into_iter()
                .map(|d| UnderlyingResolutionJson {
                    transaction_information_and_status: d
                        .tx_inf_and_sts
                        .into_iter()
                        .map(|tx| CancellationTxStatusJson {
                            cancellation_status_identification: tx.cxl_sts_id,
                            original_group_information: tx.orgnl_grp_inf.map(|g| {
                                OriginalGroupJson {
                                    original_message_identification: g.orgnl_msg_id,
                                    original_message_name_identification: g.orgnl_msg_nm_id,
                                }
                            }),
                            original_end_to_end_identification: tx.orgnl_end_to_end_id,
                            transaction_cancellation_status: tx.tx_cxl_sts,
                            cancellation_status_reason_information: tx
                                .cxl_sts_rsn_inf
                                .into_iter()
                                .filter_map(|r| {
                                    r.rsn.map(|rc| ReturnReasonJson {
                                        code: rc.cd,
                                        proprietary: rc.prtry,
                                    })
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

impl From<Pacs009Json> for Pacs009Document {
    fn from(json: Pacs009Json) -> Self {
        Pacs009Document {
            xmlns: Some(PACS_009_NAMESPACE.to_string()),
            fi_cdt_trf: FinancialInstitutionCreditTransferV13 {
                grp_hdr: group_header_to_iso(json.group_header),
                cdt_trf_tx_inf: json
                    .credit_transfer_transaction
                    .into_iter()
                    .map(|tx| CreditTransferTransaction79 {
                        pmt_id: PaymentIdentification13 {
                            instr_id: tx.payment_identification.instruction_identification,
                            end_to_end_id: tx.payment_identification.end_to_end_identification,
                            tx_id: tx.payment_identification.transaction_identification,
                            uetr: tx.payment_identification.uetr,
                        },
                        intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
                            ccy: tx.settlement_amount.currency,
                            value: tx.settlement_amount.amount,
                        },
                        dbtr: agent_to_iso(tx.debtor),
                        dbtr_agt: tx.debtor_agent.map(agent_to_iso),
                        cdtr_agt: tx.creditor_agent.map(agent_to_iso),
                        cdtr: agent_to_iso(tx.creditor),
                        rmt_inf: tx.remittance_information.map(|r| RemittanceInformation26 {
                            ustrd: r.unstructured,
                        }),
                    })
                    .collect(),
            },
        }
    }
}

impl From<Pacs009Document> for Pacs009Json {
    fn from(doc: Pacs009Document) -> Self {
        let trf = doc.fi_cdt_trf;
        Pacs009Json {
            group_header: group_header_from_iso(trf.grp_hdr),
            credit_transfer_transaction: trf
                .cdt_trf_tx_inf
                .into_iter()
                .map(|tx| FiCreditTransferTransactionJson {
                    payment_identification: PaymentIdentificationJson {
                        instruction_identification: tx.pmt_id.instr_id,
                        end_to_end_identification: tx.pmt_id.end_to_end_id,
                        transaction_identification: tx.pmt_id.tx_id,
                        uetr: tx.pmt_id.uetr,
                    },
                    settlement_amount: AmountJson {
                        amount: tx.intr_bk_sttlm_amt.value,
                        currency: tx.intr_bk_sttlm_amt.ccy,
                    },
                    debtor: agent_from_iso(tx.dbtr),
                    debtor_agent: tx.dbtr_agt.map(agent_from_iso),
                    creditor_agent: tx.cdtr_agt.map(agent_from_iso),
                    creditor: agent_from_iso(tx.cdtr),
                    remittance_information: tx.rmt_inf.map(|r| RemittanceInformationJson {
                        unstructured: r.ustrd,
                    }),
                })
                .collect(),
        }
    }
}
