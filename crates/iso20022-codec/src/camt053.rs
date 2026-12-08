use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::pacs008::ActiveCurrencyAndAmount;

/// Official ISO 20022 `camt.053.001.14` XML namespace.
pub const CAMT_053_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:camt.053.001.14";

/// Root ISO 20022 `camt.053.001.14` Bank-to-Customer Statement document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Document")]
pub struct Camt053Document {
    #[serde(rename = "@xmlns", default, skip_serializing_if = "Option::is_none")]
    pub xmlns: Option<String>,
    #[serde(rename = "BkToCstmrStmt")]
    pub bk_to_cstmr_stmt: BankToCustomerStatementV14,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankToCustomerStatementV14 {
    #[serde(rename = "GrpHdr")]
    pub grp_hdr: GroupHeader116,
    #[serde(rename = "Stmt", default)]
    pub stmt: Vec<AccountStatement15>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupHeader116 {
    #[serde(rename = "MsgId")]
    pub msg_id: String,
    #[serde(rename = "CreDtTm")]
    pub cre_dt_tm: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountStatement15 {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "CreDtTm", default, skip_serializing_if = "Option::is_none")]
    pub cre_dt_tm: Option<String>,
    #[serde(rename = "Acct")]
    pub acct: CashAccount43,
    #[serde(rename = "Bal", default)]
    pub bal: Vec<CashBalance8>,
    #[serde(rename = "Ntry", default, skip_serializing_if = "Vec::is_empty")]
    pub ntry: Vec<ReportEntry16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashAccount43 {
    #[serde(rename = "Id")]
    pub id: AccountIdentification4Choice,
    #[serde(rename = "Ccy", default, skip_serializing_if = "Option::is_none")]
    pub ccy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountIdentification4Choice {
    #[serde(rename = "Othr")]
    pub othr: GenericAccountIdentification1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericAccountIdentification1 {
    #[serde(rename = "Id")]
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashBalance8 {
    #[serde(rename = "Tp")]
    pub tp: BalanceType13,
    #[serde(rename = "Amt")]
    pub amt: ActiveCurrencyAndAmount,
    #[serde(rename = "CdtDbtInd")]
    pub cdt_dbt_ind: CreditDebitCode,
    #[serde(rename = "Dt")]
    pub dt: DateAndDateTime2Choice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateAndDateTime2Choice {
    #[serde(rename = "DtTm")]
    pub dt_tm: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BalanceType13 {
    #[serde(rename = "CdOrPrtry")]
    pub cd_or_prtry: BalanceType10Choice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BalanceType10Choice {
    #[serde(rename = "Cd")]
    pub cd: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreditDebitCode {
    CRDT,
    DBIT,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportEntry16 {
    #[serde(rename = "NtryRef", default, skip_serializing_if = "Option::is_none")]
    pub ntry_ref: Option<String>,
    #[serde(rename = "Amt")]
    pub amt: ActiveCurrencyAndAmount,
    #[serde(rename = "CdtDbtInd")]
    pub cdt_dbt_ind: CreditDebitCode,
    #[serde(rename = "Sts")]
    pub sts: EntryStatus1Choice,
    #[serde(rename = "BkTxCd")]
    pub bk_tx_cd: BankTransactionCodeStructure4,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryStatus1Choice {
    #[serde(rename = "Cd")]
    pub cd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankTransactionCodeStructure4 {
    #[serde(rename = "Domn", default, skip_serializing_if = "Option::is_none")]
    pub domn: Option<BankTransactionCodeStructure5>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankTransactionCodeStructure5 {
    #[serde(rename = "Cd")]
    pub cd: String,
    #[serde(rename = "Fmly")]
    pub fmly: BankTransactionCodeStructure6,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankTransactionCodeStructure6 {
    #[serde(rename = "Cd")]
    pub cd: String,
    #[serde(rename = "SubFmlyCd")]
    pub sub_fmly_cd: String,
}

/// Helper to build a single-participant `camt.053.001.14` DNS settlement statement.
#[allow(clippy::too_many_arguments)]
pub fn build_statement(
    msg_id: String,
    statement_id: String,
    created_at: String,
    participant_bic: String,
    currency: String,
    opening_balance: Decimal,
    closing_balance: Decimal,
    net_delta: Decimal,
) -> Camt053Document {
    let balance = |code: &str, amount: Decimal| CashBalance8 {
        tp: BalanceType13 {
            cd_or_prtry: BalanceType10Choice {
                cd: code.to_string(),
            },
        },
        amt: ActiveCurrencyAndAmount {
            ccy: currency.clone(),
            value: amount.abs(),
        },
        cdt_dbt_ind: if amount >= Decimal::ZERO {
            CreditDebitCode::CRDT
        } else {
            CreditDebitCode::DBIT
        },
        dt: DateAndDateTime2Choice {
            dt_tm: created_at.clone(),
        },
    };

    let ntry = if net_delta.is_zero() {
        Vec::new()
    } else {
        vec![ReportEntry16 {
            ntry_ref: Some(statement_id.clone()),
            amt: ActiveCurrencyAndAmount {
                ccy: currency.clone(),
                value: net_delta.abs(),
            },
            cdt_dbt_ind: if net_delta > Decimal::ZERO {
                CreditDebitCode::CRDT
            } else {
                CreditDebitCode::DBIT
            },
            sts: EntryStatus1Choice {
                cd: "BOOK".to_string(),
            },
            bk_tx_cd: BankTransactionCodeStructure4 {
                domn: Some(BankTransactionCodeStructure5 {
                    cd: "PMNT".to_string(),
                    fmly: BankTransactionCodeStructure6 {
                        cd: "IRCT".to_string(),
                        sub_fmly_cd: "DMCT".to_string(),
                    },
                }),
            },
        }]
    };

    Camt053Document {
        xmlns: Some(CAMT_053_NAMESPACE.to_string()),
        bk_to_cstmr_stmt: BankToCustomerStatementV14 {
            grp_hdr: GroupHeader116 {
                msg_id,
                cre_dt_tm: created_at.clone(),
            },
            stmt: vec![AccountStatement15 {
                id: statement_id,
                cre_dt_tm: Some(created_at.clone()),
                acct: CashAccount43 {
                    id: AccountIdentification4Choice {
                        othr: GenericAccountIdentification1 {
                            id: participant_bic,
                        },
                    },
                    ccy: Some(currency.clone()),
                },
                bal: vec![
                    balance("OPBD", opening_balance),
                    balance("CLBD", closing_balance),
                ],
                ntry,
            }],
        },
    }
}
