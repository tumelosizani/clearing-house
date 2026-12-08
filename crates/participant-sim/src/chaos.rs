use std::sync::atomic::{AtomicU64, Ordering};

use iso20022_codec::{
    ActiveCurrencyAndAmount, BranchAndFinancialInstitutionIdentification8, ChargeBearerType1Code,
    CreditTransferTransaction73, FIToFICustomerCreditTransferV14,
    FinancialInstitutionIdentification23, GroupHeader131, MessageFormat, PACS_008_NAMESPACE,
    Pacs008Document, Pacs008Json, PartyIdentification272, PaymentIdentification13,
    SettlementInstruction15, SettlementMethod1Code, encode,
};
use rust_decimal::Decimal;

use crate::debtor::DebtorConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChaosFault {
    DuplicateEndToEndId,
    InvalidDebtorBic,
    ExcessiveAmount,
    MalformedPayload,
}

/// Fast deterministic xorshift64 PRNG for chaos injection.
#[derive(Debug, Clone)]
pub(crate) struct XorShift64(u64);

impl XorShift64 {
    pub(crate) fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub(crate) fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

pub(crate) fn next_unit_f64(state: &AtomicU64) -> f64 {
    let mut current = state.load(Ordering::Relaxed);
    loop {
        let mut rng = XorShift64::new(current);
        let val = rng.next_f64();
        match state.compare_exchange_weak(current, rng.0, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return val,
            Err(actual) => current = actual,
        }
    }
}

pub(crate) fn select_chaos_fault(
    rng: &mut XorShift64,
    chaos_rate: f64,
    seq: u64,
) -> Option<ChaosFault> {
    if chaos_rate <= 0.0 || rng.next_f64() >= chaos_rate {
        return None;
    }
    Some(match seq % 4 {
        0 => ChaosFault::DuplicateEndToEndId,
        1 => ChaosFault::InvalidDebtorBic,
        2 => ChaosFault::ExcessiveAmount,
        _ => ChaosFault::MalformedPayload,
    })
}

pub(crate) fn build_payload(
    cfg: &DebtorConfig,
    seq: u64,
    fault: Option<ChaosFault>,
) -> Result<String, iso20022_codec::CodecError> {
    if fault == Some(ChaosFault::MalformedPayload) {
        return Ok(match cfg.format {
            MessageFormat::Xml => "<Document><Broken></Document>".to_string(),
            MessageFormat::Json => "{\"broken\":true}".to_string(),
        });
    }

    let e2e = if fault == Some(ChaosFault::DuplicateEndToEndId) && seq > 1 {
        format!("E2E-SIM-{}", seq - 1)
    } else {
        format!("E2E-SIM-{seq}")
    };
    let debtor_bic = if fault == Some(ChaosFault::InvalidDebtorBic) {
        "BAD".to_string()
    } else {
        cfg.debtor_bic.clone()
    };
    let amount = if fault == Some(ChaosFault::ExcessiveAmount) {
        Decimal::new(99_999_999_900, 2)
    } else {
        Decimal::new(1000, 2)
    };

    let doc = Pacs008Document {
        xmlns: Some(PACS_008_NAMESPACE.to_string()),
        fi_to_fi_cstmr_cdt_trf: FIToFICustomerCreditTransferV14 {
            grp_hdr: GroupHeader131 {
                msg_id: format!("MSG-SIM-{seq}"),
                cre_dt_tm: chrono::Utc::now().to_rfc3339(),
                nb_of_txs: "1".to_string(),
                ttl_intr_bk_sttlm_amt: None,
                intr_bk_sttlm_dt: None,
                sttlm_inf: SettlementInstruction15 {
                    sttlm_mtd: SettlementMethod1Code::CLRG,
                    clr_sys: None,
                },
            },
            cdt_trf_tx_inf: vec![CreditTransferTransaction73 {
                pmt_id: PaymentIdentification13 {
                    instr_id: None,
                    end_to_end_id: e2e,
                    tx_id: None,
                    uetr: None,
                },
                intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
                    ccy: cfg.currency.clone(),
                    value: amount,
                },
                chrg_br: ChargeBearerType1Code::SLEV,
                dbtr: PartyIdentification272 {
                    nm: Some("Sim Debtor".to_string()),
                },
                dbtr_acct: None,
                dbtr_agt: BranchAndFinancialInstitutionIdentification8 {
                    fin_instn_id: FinancialInstitutionIdentification23 {
                        bicfi: Some(debtor_bic),
                        clr_sys_mmb_id: None,
                        nm: None,
                        othr: None,
                    },
                },
                cdtr_agt: BranchAndFinancialInstitutionIdentification8 {
                    fin_instn_id: FinancialInstitutionIdentification23 {
                        bicfi: Some(cfg.creditor_bic.clone()),
                        clr_sys_mmb_id: None,
                        nm: None,
                        othr: None,
                    },
                },
                cdtr: PartyIdentification272 {
                    nm: Some("Sim Creditor".to_string()),
                },
                cdtr_acct: None,
                rmt_inf: None,
            }],
        },
    };

    match cfg.format {
        MessageFormat::Xml => encode(&doc, MessageFormat::Xml),
        MessageFormat::Json => encode(&Pacs008Json::from(doc), MessageFormat::Json),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn builds_valid_and_chaos_payloads() {
        let cfg = DebtorConfig {
            gateway_url: "http://127.0.0.1:8080".into(),
            debtor_bic: "BANKUS33".into(),
            creditor_bic: "BANKGB2L".into(),
            currency: "USD".into(),
            tps: 10,
            duration: Duration::from_secs(1),
            concurrency: 2,
            format: MessageFormat::Json,
            chaos_rate: 0.5,
            seed: 42,
        };
        let valid = build_payload(&cfg, 1, None).unwrap();
        assert!(valid.contains("\"bicfi\":\"BANKUS33\""));

        let bad_bic = build_payload(&cfg, 2, Some(ChaosFault::InvalidDebtorBic)).unwrap();
        assert!(bad_bic.contains("\"bicfi\":\"BAD\""));

        let malformed = build_payload(&cfg, 3, Some(ChaosFault::MalformedPayload)).unwrap();
        assert!(malformed.contains("broken"));
    }
}
