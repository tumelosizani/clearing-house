use std::num::NonZeroU16;

use iso20022_codec::{
    MessageFormat, Pacs004Document, Pacs009Document, Pacs028Document, TransactionStatus,
    decode_pacs004, decode_pacs009, decode_pacs028,
};
use rust_decimal::Decimal;
use serde::Serialize;
use switch_domain::{
    ClearingError, Currency, EndToEndId, ParticipantId, Payment, PaymentInstruction, PaymentKey,
    SettlementState, SwitchError,
};
use switch_postgres::{ClearingStore, DispatchRequest, StorageError};

use crate::{
    archive::{ArchiveError, MessageArchiver},
    error::AppError,
    services::{
        ParticipantService, StatusOutcome, parse_agent_id, parse_pacs008_instruction,
        verify_mtls_sender,
    },
    xmldsig::XmlDsigVerifier,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentView {
    pub debtor: String,
    pub creditor: String,
    pub end_to_end_id: String,
    pub currency: String,
    pub amount: Decimal,
    pub state: SettlementState,
    pub reason_code: Option<String>,
}

impl From<&Payment> for PaymentView {
    fn from(payment: &Payment) -> Self {
        let reason_code = payment
            .rejection
            .and_then(|r| r.iso_reason_code().map(str::to_owned))
            .or_else(|| payment.return_reason.clone());
        Self {
            debtor: payment.instruction.key.debtor.as_str().to_owned(),
            creditor: payment.instruction.creditor.as_str().to_owned(),
            end_to_end_id: payment.instruction.key.end_to_end_id.0.clone(),
            currency: payment.instruction.currency.0.clone(),
            amount: payment.instruction.amount,
            state: payment.state,
            reason_code,
        }
    }
}

#[derive(Clone)]
pub struct PaymentService {
    pub clearing: ClearingStore,
    pub participants: Option<ParticipantService>,
    pub creditor: Option<NonZeroU16>,
    pub xmldsig: Option<XmlDsigVerifier>,
    pub archiver: Option<MessageArchiver>,
}

impl PaymentService {
    pub async fn submit_pacs008(
        &self,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<StatusOutcome, AppError> {
        if inbound == MessageFormat::Xml
            && let Some(verifier) = self.xmldsig.as_ref()
        {
            verifier.verify_xml(body)?;
        }

        let parsed = parse_pacs008_instruction(body, inbound)?;
        verify_mtls_sender(self.participants.as_ref(), cert_bic, &parsed.dbtr_raw).await?;
        let outcome = match parsed.instruction {
            Ok(instruction) => {
                if let Some(archiver) = self.archiver.as_ref() {
                    handle_archive_result(
                        archiver,
                        archiver.archive_pacs008(&parsed.doc, inbound, body).await,
                        "pacs.008",
                    )?;
                }
                let routing = match self.participants.as_ref() {
                    Some(svc) => {
                        svc.resolve_payment_routing(
                            &instruction.key.debtor,
                            &instruction.creditor,
                            &instruction.currency,
                            instruction.amount,
                        )
                        .await
                    }
                    None => Ok(None),
                };
                match routing {
                    Ok(Some(route)) => {
                        let dispatch = (route.creditor_endpoint_url.is_some()
                            || self.creditor.is_some())
                        .then(|| DispatchRequest {
                            message_id: &parsed.msg_id,
                            format: inbound,
                            payload: body,
                            port: self.creditor,
                            endpoint_url: route.creditor_endpoint_url.as_deref(),
                        });
                        self.clearing
                            .submit_with_settlement_and_dispatch(
                                instruction,
                                route.settlement_debtor,
                                route.settlement_creditor,
                                dispatch,
                            )
                            .await
                    }
                    Ok(None) => {
                        self.clearing
                            .submit_with_dispatch(
                                instruction,
                                self.creditor.map(|port| DispatchRequest {
                                    message_id: &parsed.msg_id,
                                    format: inbound,
                                    payload: body,
                                    port: Some(port),
                                    endpoint_url: None,
                                }),
                            )
                            .await
                    }
                    Err(err) => Err(err),
                }
            }
            Err(error) => Err(error.into()),
        };

        let (status, reason_code) = match outcome {
            Ok(Payment {
                state: SettlementState::Reserved,
                ..
            }) => (TransactionStatus::AcceptedCustomerProfile, None),
            Ok(Payment {
                state: SettlementState::Settled,
                ..
            }) => (TransactionStatus::AcceptedSettlementCompleted, None),
            Ok(Payment {
                state: SettlementState::Rejected,
                rejection,
                ..
            }) => (
                TransactionStatus::Rejected,
                rejection.and_then(|reason| reason.iso_reason_code()),
            ),
            Ok(payment) => {
                return Err(AppError::Internal(format!(
                    "unexpected payment state: {:?}",
                    payment.state
                )));
            }
            Err(StorageError::Clearing(ClearingError::Scheme(error))) => {
                (TransactionStatus::Rejected, Some(error.iso_reason_code()))
            }
            Err(err) => return Err(err.into()),
        };

        Ok(StatusOutcome {
            msg_id: parsed.msg_id,
            original_end_to_end_id: parsed.end_to_end_id,
            status,
            reason_code,
        })
    }

    pub async fn return_pacs004(
        &self,
        body: &str,
        inbound: MessageFormat,
    ) -> Result<StatusOutcome, AppError> {
        let doc: Pacs004Document = decode_pacs004(body, inbound)?;
        let grp_hdr = doc.group_header();
        let tx_count = doc.transaction_count();
        let first_tx = doc
            .first_transaction()
            .ok_or_else(|| AppError::BadRequest("pacs.004 requires at least one TxInf".into()))?;

        if grp_hdr.nb_of_txs != tx_count.to_string() {
            return Err(AppError::BadRequest(
                "GrpHdr.NbOfTxs does not match TxInf count".into(),
            ));
        }

        if tx_count != 1 {
            return Err(AppError::BadRequest(
                "pacs.004 supports exactly one TxInf".into(),
            ));
        }

        let debtor_res = match first_tx.dbtr_agt.as_ref() {
            Some(agent) => parse_agent_id(&agent.fin_instn_id),
            None => Err(SwitchError::InvalidParticipant(String::new())),
        };

        let outcome = match debtor_res {
            Ok(debtor) => {
                if let Some(archiver) = self.archiver.as_ref() {
                    handle_archive_result(
                        archiver,
                        archiver.archive_pacs004(&doc, inbound, body).await,
                        "pacs.004",
                    )?;
                }
                self.clearing
                    .return_payment(
                        &PaymentKey {
                            debtor,
                            end_to_end_id: EndToEndId(first_tx.orgnl_end_to_end_id.clone()),
                        },
                        first_tx.rtrd_intr_bk_sttlm_amt.value,
                        first_tx.primary_reason_code(),
                    )
                    .await
            }
            Err(error) => Err(ClearingError::from(error).into()),
        };

        let (status, reason_code) = match outcome {
            Ok(Payment {
                state: SettlementState::Returned,
                ..
            }) => (TransactionStatus::AcceptedSettlementCompleted, None),
            Ok(payment) => {
                return Err(AppError::Internal(format!(
                    "unexpected payment state on return: {:?}",
                    payment.state
                )));
            }
            Err(StorageError::Clearing(ClearingError::Scheme(error))) => {
                (TransactionStatus::Rejected, Some(error.iso_reason_code()))
            }
            Err(err) => return Err(err.into()),
        };

        Ok(StatusOutcome {
            msg_id: grp_hdr.msg_id.clone(),
            original_end_to_end_id: first_tx.orgnl_end_to_end_id.clone(),
            status,
            reason_code,
        })
    }

    pub async fn get_payment(
        &self,
        debtor: &str,
        end_to_end_id: &str,
        cert_bic: Option<&str>,
    ) -> Result<Payment, AppError> {
        let debtor_id = ParticipantId::new(debtor).map_err(ClearingError::from)?;
        if end_to_end_id.trim().is_empty() {
            return Err(AppError::BadRequest("endToEndId must not be empty".into()));
        }

        let key = PaymentKey {
            debtor: debtor_id,
            end_to_end_id: EndToEndId(end_to_end_id.to_owned()),
        };
        let payment = self
            .clearing
            .payment(&key)
            .await?
            .ok_or_else(|| AppError::NotFound("payment not found".into()))?;

        if let Some(bic) = cert_bic
            && bic != payment.instruction.key.debtor.as_str()
            && bic != payment.instruction.creditor.as_str()
        {
            return Err(AppError::Forbidden(
                "mTLS certificate BIC is not a party to this payment",
            ));
        }

        Ok(payment)
    }

    pub async fn query_status_pacs028(
        &self,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<StatusOutcome, AppError> {
        if inbound == MessageFormat::Xml
            && let Some(verifier) = self.xmldsig.as_ref()
        {
            verifier.verify_xml(body)?;
        }

        let doc: Pacs028Document = decode_pacs028(body, inbound)?;
        let tx_count = doc.transaction_count();
        if tx_count == 0 {
            return Err(AppError::BadRequest(
                "pacs.028 requires at least one TxInf".into(),
            ));
        }
        if tx_count != 1 {
            return Err(AppError::BadRequest(
                "pacs.028 supports exactly one TxInf".into(),
            ));
        }
        let first_tx = doc
            .first_transaction()
            .ok_or_else(|| AppError::BadRequest("pacs.028 requires at least one TxInf".into()))?;

        let end_to_end_id = first_tx
            .orgnl_end_to_end_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::BadRequest("pacs.028 TxInf requires OrgnlEndToEndId".into())
            })?;

        let debtor_agent = doc.resolve_debtor_agent(first_tx).ok_or_else(|| {
            AppError::BadRequest(
                "pacs.028 requires debtor agent in OrgnlTxRef.DbtrAgt or InstgAgt".into(),
            )
        })?;
        let debtor = parse_agent_id(debtor_agent).map_err(ClearingError::from)?;

        let payment = self
            .get_payment(debtor.as_str(), end_to_end_id, cert_bic)
            .await?;

        let (status, reason_code) = match payment.state {
            SettlementState::Pending | SettlementState::Reserved => {
                (TransactionStatus::AcceptedCustomerProfile, None)
            }
            SettlementState::Settled | SettlementState::Returned => {
                (TransactionStatus::AcceptedSettlementCompleted, None)
            }
            SettlementState::Rejected => (
                TransactionStatus::Rejected,
                payment.rejection.and_then(|r| r.iso_reason_code()),
            ),
        };

        Ok(StatusOutcome {
            msg_id: doc.group_header().msg_id.clone(),
            original_end_to_end_id: end_to_end_id.to_owned(),
            status,
            reason_code,
        })
    }

    pub async fn submit_pacs009(
        &self,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
        settlement_authority_bic: Option<&str>,
    ) -> Result<StatusOutcome, AppError> {
        if inbound == MessageFormat::Xml
            && let Some(verifier) = self.xmldsig.as_ref()
        {
            verifier.verify_xml(body)?;
        }

        let doc: Pacs009Document = decode_pacs009(body, inbound)?;
        let grp_hdr = doc.group_header();
        let tx_count = doc.transaction_count();
        let first_tx = doc.first_transaction().ok_or_else(|| {
            AppError::BadRequest("pacs.009 requires at least one CdtTrfTxInf".into())
        })?;

        if grp_hdr.nb_of_txs != tx_count.to_string() {
            return Err(AppError::BadRequest(
                "GrpHdr.NbOfTxs does not match CdtTrfTxInf count".into(),
            ));
        }
        if tx_count != 1 {
            return Err(AppError::BadRequest(
                "pacs.009 supports exactly one CdtTrfTxInf".into(),
            ));
        }

        let dbtr_fin = first_tx
            .dbtr_agt
            .as_ref()
            .map(|a| &a.fin_instn_id)
            .unwrap_or(&first_tx.dbtr.fin_instn_id);
        let cdtr_fin = first_tx
            .cdtr_agt
            .as_ref()
            .map(|a| &a.fin_instn_id)
            .unwrap_or(&first_tx.cdtr.fin_instn_id);

        let debtor_raw = dbtr_fin.participant_id().unwrap_or_default().to_string();
        verify_mtls_sender(self.participants.as_ref(), cert_bic, &debtor_raw).await?;

        let msg_id = grp_hdr.msg_id.clone();
        let end_to_end_id = first_tx.pmt_id.end_to_end_id.clone();
        let currency = Currency(first_tx.intr_bk_sttlm_amt.ccy.clone());
        let amount = first_tx.intr_bk_sttlm_amt.value;

        let (status, reason_code) = match (parse_agent_id(dbtr_fin), parse_agent_id(cdtr_fin)) {
            (Ok(debtor), Ok(creditor)) => {
                if let Some(archiver) = self.archiver.as_ref() {
                    handle_archive_result(
                        archiver,
                        archiver.archive_pacs009(&doc, inbound, body).await,
                        "pacs.009",
                    )?;
                }
                if settlement_authority_bic == Some(debtor.as_str()) {
                    match self
                        .clearing
                        .credit_position(&creditor, &currency, amount)
                        .await
                    {
                        Ok(_) => (TransactionStatus::AcceptedSettlementCompleted, None),
                        Err(StorageError::Clearing(ClearingError::Scheme(e))) => {
                            (TransactionStatus::Rejected, Some(e.iso_reason_code()))
                        }
                        Err(err) => return Err(err.into()),
                    }
                } else if settlement_authority_bic == Some(creditor.as_str()) {
                    match self
                        .clearing
                        .debit_position(&debtor, &currency, amount)
                        .await
                    {
                        Ok(_) => (TransactionStatus::AcceptedSettlementCompleted, None),
                        Err(StorageError::Clearing(ClearingError::Scheme(e))) => {
                            (TransactionStatus::Rejected, Some(e.iso_reason_code()))
                        }
                        Err(err) => return Err(err.into()),
                    }
                } else {
                    let instruction = PaymentInstruction {
                        key: PaymentKey {
                            debtor,
                            end_to_end_id: EndToEndId(end_to_end_id.clone()),
                        },
                        creditor,
                        currency,
                        amount,
                    };
                    let routing = match self.participants.as_ref() {
                        Some(svc) => {
                            svc.resolve_payment_routing(
                                &instruction.key.debtor,
                                &instruction.creditor,
                                &instruction.currency,
                                instruction.amount,
                            )
                            .await
                        }
                        None => Ok(None),
                    };
                    let outcome = match routing {
                        Ok(Some(route)) => {
                            self.clearing
                                .settle_fi_transfer(
                                    instruction,
                                    route.settlement_debtor,
                                    route.settlement_creditor,
                                )
                                .await
                        }
                        Ok(None) => {
                            let d = instruction.key.debtor.clone();
                            let c = instruction.creditor.clone();
                            self.clearing.settle_fi_transfer(instruction, d, c).await
                        }
                        Err(err) => Err(err),
                    };
                    match outcome {
                        Ok(Payment {
                            state: SettlementState::Settled,
                            ..
                        }) => (TransactionStatus::AcceptedSettlementCompleted, None),
                        Ok(Payment {
                            state: SettlementState::Rejected,
                            rejection,
                            ..
                        }) => (
                            TransactionStatus::Rejected,
                            rejection.and_then(|r| r.iso_reason_code()),
                        ),
                        Ok(p) => {
                            return Err(AppError::Internal(format!(
                                "unexpected payment state for pacs.009: {:?}",
                                p.state
                            )));
                        }
                        Err(StorageError::Clearing(ClearingError::Scheme(e))) => {
                            (TransactionStatus::Rejected, Some(e.iso_reason_code()))
                        }
                        Err(err) => return Err(err.into()),
                    }
                }
            }
            (Err(e), _) | (_, Err(e)) => (TransactionStatus::Rejected, Some(e.iso_reason_code())),
        };

        Ok(StatusOutcome {
            msg_id,
            original_end_to_end_id: end_to_end_id,
            status,
            reason_code,
        })
    }
}

pub(crate) fn handle_archive_result(
    archiver: &MessageArchiver,
    result: Result<(), ArchiveError>,
    msg_type: &str,
) -> Result<(), AppError> {
    if let Err(err) = result {
        if archiver.is_required() {
            return Err(err.into());
        }
        tracing::warn!(error = %err, msg_type, "failed to archive payload; continuing");
    }
    Ok(())
}
