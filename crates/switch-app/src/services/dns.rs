use iso20022_codec::{Camt053Document, MessageFormat, TransactionStatus, camt053};
use switch_domain::{ClearingError, ParticipantId};
use switch_postgres::{DnsStatementRow, DnsStore, StorageError};

use crate::{
    error::AppError,
    services::{ParticipantService, StatusOutcome, parse_pacs008_instruction, verify_mtls_sender},
};

#[derive(Clone)]
pub struct DnsService {
    pub dns: DnsStore,
    pub participants: Option<ParticipantService>,
}

impl DnsService {
    pub async fn submit_pacs008(
        &self,
        batch_id: &str,
        body: &str,
        inbound: MessageFormat,
        cert_bic: Option<&str>,
    ) -> Result<StatusOutcome, AppError> {
        let parsed = parse_pacs008_instruction(body, inbound)?;
        verify_mtls_sender(self.participants.as_ref(), cert_bic, &parsed.dbtr_raw).await?;
        let res = match parsed.instruction {
            Ok(instruction) => {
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
                        self.dns
                            .submit_dns_with_settlement(
                                batch_id,
                                instruction,
                                &route.settlement_debtor,
                                &route.settlement_creditor,
                            )
                            .await
                    }
                    Ok(None) => self.dns.submit_dns(batch_id, instruction).await,
                    Err(err) => Err(err),
                }
            }
            Err(error) => Err(error.into()),
        };

        let (status, reason_code) = match res {
            Ok(()) => (TransactionStatus::AcceptedCustomerProfile, None),
            Err(StorageError::Clearing(ClearingError::Scheme(e))) => {
                (TransactionStatus::Rejected, Some(e.iso_reason_code()))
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

    pub async fn close_batch(&self, batch_id: &str) -> Result<Vec<Camt053Document>, AppError> {
        let rows = self.dns.close_dns_batch(batch_id).await?;
        Ok(rows
            .into_iter()
            .map(|row| statement_from_row(batch_id, row))
            .collect())
    }

    pub async fn get_statement(
        &self,
        batch_id: &str,
        bic: String,
    ) -> Result<Camt053Document, AppError> {
        let bic = ParticipantId::new(bic)?;
        let row = self
            .dns
            .get_dns_statement(batch_id, &bic)
            .await?
            .ok_or_else(|| AppError::NotFound("statement not found".into()))?;
        Ok(statement_from_row(batch_id, row))
    }
}

fn statement_from_row(batch_id: &str, row: DnsStatementRow) -> Camt053Document {
    camt053::build_statement(
        format!("CAMT-{batch_id}-{}", row.participant),
        format!("{batch_id}-{}", row.participant),
        "2026-11-28T00:00:00Z".into(),
        row.participant,
        row.currency,
        row.opening_available,
        row.closing_available,
        row.net_delta,
    )
}
