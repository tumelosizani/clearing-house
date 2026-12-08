use iso20022_codec::{
    CAMT_029_NAMESPACE, Camt029Document, Camt056Document, CancellationTransactionStatus, Case6,
    CaseAssignment6, InvestigationStatus6Choice, MessageFormat, ResolutionOfInvestigationV14,
    UnderlyingTransaction35, decode_camt029, decode_camt056, encode_camt056,
};
use switch_domain::{ClearingError, EndToEndId, ParticipantId, PaymentKey};
use switch_postgres::{ClearingStore, RecallDispatchRequest, RecallRecord, RecallStore};

use crate::{
    archive::MessageArchiver,
    error::AppError,
    services::{
        ParticipantService, parse_agent_id, payments::handle_archive_result, verify_mtls_sender,
    },
    xmldsig::XmlDsigVerifier,
};

#[derive(Clone)]
pub struct RecallService {
    pub recalls: RecallStore,
    pub clearing: ClearingStore,
    pub participants: Option<ParticipantService>,
    pub xmldsig: Option<XmlDsigVerifier>,
    pub archiver: Option<MessageArchiver>,
}

impl RecallService {
    pub async fn submit_camt056(
        &self,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<Camt029Document, AppError> {
        if inbound == MessageFormat::Xml
            && let Some(verifier) = self.xmldsig.as_ref()
        {
            verifier.verify_xml(body)?;
        }

        let doc: Camt056Document = decode_camt056(body, inbound)?;
        let tx_count = doc.transaction_count();
        if tx_count == 0 {
            return Err(AppError::BadRequest(
                "camt.056 requires at least one TxInf".into(),
            ));
        }
        if tx_count != 1 {
            return Err(AppError::BadRequest(
                "camt.056 supports exactly one TxInf".into(),
            ));
        }

        let tx = doc
            .first_transaction()
            .ok_or_else(|| AppError::BadRequest("camt.056 requires at least one TxInf".into()))?;

        let end_to_end_id = tx
            .orgnl_end_to_end_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::BadRequest("camt.056 TxInf requires OrgnlEndToEndId".into())
            })?;

        let case_id = tx
            .case
            .as_ref()
            .map(|c| c.id.as_str())
            .or_else(|| doc.fito_fi_pmt_cxl_req.case.as_ref().map(|c| c.id.as_str()))
            .unwrap_or_else(|| doc.assignment().id.as_str())
            .trim()
            .to_owned();
        if case_id.is_empty() {
            return Err(AppError::BadRequest(
                "camt.056 requires a non-empty Case.Id or Assgnmt.Id".into(),
            ));
        }

        let debtor_fin_instn = tx
            .assgnr
            .as_ref()
            .or(doc.assignment().assgnr.agt.as_ref())
            .map(|a| &a.fin_instn_id)
            .ok_or_else(|| {
                AppError::BadRequest("camt.056 requires assigner agent (Assgnr.Agt)".into())
            })?;
        let debtor = parse_agent_id(debtor_fin_instn).map_err(ClearingError::from)?;

        verify_mtls_sender(self.participants.as_ref(), cert_bic, debtor.as_str()).await?;

        let key = PaymentKey {
            debtor: debtor.clone(),
            end_to_end_id: EndToEndId(end_to_end_id.to_owned()),
        };

        if let Some(archiver) = self.archiver.as_ref() {
            handle_archive_result(
                archiver,
                archiver.archive_camt056(&doc, &key, inbound, body).await,
                "camt.056",
            )?;
        }

        let mut creditor_endpoint = None;
        if let Some(svc) = self.participants.as_ref()
            && let Some(payment) = self.clearing.payment(&key).await?
        {
            if let Ok(p) = svc.get(payment.instruction.creditor.as_str()).await
                && p.endpoint_url.is_some()
            {
                creditor_endpoint = p.endpoint_url;
            } else if let Ok(p) = svc.get(payment.settlement_creditor.as_str()).await {
                creditor_endpoint = p.endpoint_url;
            }
        }

        let dispatch_xml = match creditor_endpoint.as_deref() {
            Some(_) => Some(match inbound {
                MessageFormat::Xml => body.to_string(),
                MessageFormat::Json => encode_camt056(&doc, MessageFormat::Xml)?,
            }),
            None => None,
        };
        let dispatch = creditor_endpoint
            .as_deref()
            .zip(dispatch_xml.as_deref())
            .map(|(endpoint_url, payload)| RecallDispatchRequest {
                format: MessageFormat::Xml,
                payload,
                endpoint_url,
            });

        let record = self
            .recalls
            .create_recall_with_dispatch(&case_id, &key, tx.primary_reason_code(), dispatch)
            .await?;

        Ok(Camt029Document {
            xmlns: Some(CAMT_029_NAMESPACE.to_string()),
            rsltn_of_invstgtn: ResolutionOfInvestigationV14 {
                assgnmt: CaseAssignment6 {
                    id: format!("RES-{}", doc.assignment().id),
                    assgnr: doc.assignment().assgne.clone(),
                    assgne: doc.assignment().assgnr.clone(),
                    cre_dt_tm: doc.assignment().cre_dt_tm.clone(),
                },
                rslvd_case: Some(Case6 {
                    id: record.case_id,
                    cretr: doc.assignment().assgnr.clone(),
                }),
                sts: InvestigationStatus6Choice {
                    conf: Some("PDCR".to_string()),
                },
                cxl_dtls: vec![UnderlyingTransaction35 {
                    tx_inf_and_sts: vec![CancellationTransactionStatus {
                        cxl_sts_id: tx.cxl_id.clone(),
                        orgnl_grp_inf: tx.orgnl_grp_inf.clone(),
                        orgnl_end_to_end_id: Some(record.end_to_end_id),
                        tx_cxl_sts: Some("PDCR".to_string()),
                        cxl_sts_rsn_inf: Vec::new(),
                    }],
                }],
            },
        })
    }

    pub async fn resolve_camt029(
        &self,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<Camt029Document, AppError> {
        if inbound == MessageFormat::Xml
            && let Some(verifier) = self.xmldsig.as_ref()
        {
            verifier.verify_xml(body)?;
        }

        let mut doc: Camt029Document = decode_camt029(body, inbound)?;
        let case_id = doc
            .case_id()
            .unwrap_or_else(|| doc.assignment().id.as_str())
            .trim()
            .to_owned();
        if case_id.is_empty() {
            return Err(AppError::BadRequest(
                "camt.029 requires RslvdCase.Id or Assgnmt.Id".into(),
            ));
        }

        let conf = doc
            .confirmation()
            .map(str::trim)
            .ok_or_else(|| AppError::BadRequest("camt.029 requires Sts.Conf".into()))?;
        let accepted = match conf {
            "CNCL" => true,
            "RJCR" => false,
            other => {
                return Err(AppError::BadRequest(format!(
                    "unsupported camt.029 Sts.Conf '{other}'; expected CNCL or RJCR"
                )));
            }
        };

        let existing = self
            .recalls
            .get_recall(&case_id)
            .await?
            .ok_or_else(|| AppError::NotFound("recall case not found".into()))?;

        let key = PaymentKey {
            debtor: ParticipantId::new(&existing.debtor).map_err(ClearingError::from)?,
            end_to_end_id: EndToEndId(existing.end_to_end_id.clone()),
        };

        if let Some(bic) = cert_bic {
            let payment = self
                .clearing
                .payment(&key)
                .await?
                .ok_or_else(|| AppError::NotFound("payment not found".into()))?;
            if bic != payment.instruction.creditor.as_str()
                && bic != payment.settlement_creditor.as_str()
            {
                return Err(AppError::Forbidden(
                    "mTLS certificate BIC is not the creditor for this recall",
                ));
            }
        }

        if let Some(archiver) = self.archiver.as_ref() {
            handle_archive_result(
                archiver,
                archiver.archive_camt029(&doc, &key, inbound, body).await,
                "camt.029",
            )?;
        }

        let resolution_code = doc
            .rsltn_of_invstgtn
            .cxl_dtls
            .first()
            .and_then(|d| d.tx_inf_and_sts.first())
            .and_then(|tx| tx.cxl_sts_rsn_inf.first())
            .and_then(|r| r.rsn.as_ref())
            .and_then(|r| r.cd.as_deref().or(r.prtry.as_deref()))
            .map(str::to_owned);

        let _ = self
            .recalls
            .resolve_recall(&case_id, accepted, resolution_code.as_deref())
            .await?;

        if doc.xmlns.is_none() {
            doc.xmlns = Some(CAMT_029_NAMESPACE.to_string());
        }
        Ok(doc)
    }

    pub async fn get_recall(&self, case_id: &str) -> Result<RecallRecord, AppError> {
        let trimmed = case_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::BadRequest("case_id must not be empty".into()));
        }
        self.recalls
            .get_recall(trimmed)
            .await?
            .ok_or_else(|| AppError::NotFound("recall case not found".into()))
    }
}
