pub mod aliases;
pub mod dns;
pub mod participants;
pub mod payments;
pub mod recalls;

pub use aliases::AliasService;
pub use dns::DnsService;
pub use participants::ParticipantService;
pub use payments::{PaymentService, PaymentView};
pub use recalls::RecallService;

use iso20022_codec::{
    AgentIdentifier, FinancialInstitutionIdentification23, MessageFormat, Pacs008,
    TransactionStatus, decode_pacs008_any,
};
use switch_domain::{
    ClearingError, Currency, EndToEndId, ParticipantBic, ParticipantId, PaymentInstruction,
    PaymentKey, SwitchError,
};

use crate::error::AppError;

/// Outcome of a `pacs.008` or `pacs.004` operation ready to be encoded as `pacs.002`.
pub struct StatusOutcome {
    pub msg_id: String,
    pub original_end_to_end_id: String,
    pub status: TransactionStatus,
    pub reason_code: Option<&'static str>,
}

pub(crate) struct ParsedPacs008 {
    pub doc: Pacs008,
    pub msg_id: String,
    pub end_to_end_id: String,
    pub dbtr_raw: String,
    pub instruction: Result<PaymentInstruction, ClearingError>,
}

/// Decodes a `pacs.008` payload and validates single-transaction cardinality,
/// building the domain [`PaymentInstruction`].
pub(crate) fn parse_pacs008_instruction(
    body: &str,
    inbound: MessageFormat,
) -> Result<ParsedPacs008, AppError> {
    let doc: Pacs008 = decode_pacs008_any(body, inbound)?;
    let grp_hdr = doc.group_header();
    let tx_count = doc.transaction_count();
    let first_tx = doc
        .first_transaction()
        .ok_or_else(|| AppError::BadRequest("pacs.008 requires at least one CdtTrfTxInf".into()))?;

    if grp_hdr.nb_of_txs != tx_count.to_string() {
        return Err(AppError::BadRequest(
            "GrpHdr.NbOfTxs does not match CdtTrfTxInf count".into(),
        ));
    }

    if tx_count != 1 {
        return Err(AppError::BadRequest(
            "pacs.008 supports exactly one CdtTrfTxInf".into(),
        ));
    }

    let dbtr_raw = first_tx
        .dbtr_agt
        .fin_instn_id
        .participant_id()
        .unwrap_or_default()
        .to_string();

    let msg_id = grp_hdr.msg_id.clone();
    let end_to_end_id = first_tx.pmt_id.end_to_end_id.clone();
    let instruction = match (
        parse_agent_id(&first_tx.dbtr_agt.fin_instn_id),
        parse_agent_id(&first_tx.cdtr_agt.fin_instn_id),
    ) {
        (Ok(debtor), Ok(creditor)) => Ok(PaymentInstruction {
            key: PaymentKey {
                debtor,
                end_to_end_id: EndToEndId(end_to_end_id.clone()),
            },
            creditor,
            currency: Currency(first_tx.intr_bk_sttlm_amt.ccy.clone()),
            amount: first_tx.intr_bk_sttlm_amt.value,
        }),
        (Err(err), _) | (_, Err(err)) => Err(ClearingError::from(err)),
    };

    Ok(ParsedPacs008 {
        doc,
        msg_id,
        end_to_end_id,
        dbtr_raw,
        instruction,
    })
}

pub(crate) async fn verify_mtls_sender(
    participants: Option<&ParticipantService>,
    cert_bic: Option<&str>,
    dbtr_raw: &str,
) -> Result<(), AppError> {
    let Some(cert_bic) = cert_bic else {
        return Ok(());
    };
    if cert_bic == dbtr_raw {
        return Ok(());
    }
    if let Some(svc) = participants
        && svc.is_sponsor_of(cert_bic, dbtr_raw).await
    {
        return Ok(());
    }
    Err(AppError::Forbidden(
        "mTLS certificate BIC does not match DbtrAgt",
    ))
}

pub(crate) fn parse_agent_id(
    fin_instn_id: &FinancialInstitutionIdentification23,
) -> Result<ParticipantId, SwitchError> {
    match fin_instn_id.agent_identifier() {
        Some(AgentIdentifier::Bic(bic)) => ParticipantBic::new(bic).map(ParticipantId::from),
        Some(AgentIdentifier::MemberId(id) | AgentIdentifier::Other(id)) => ParticipantId::new(id),
        None => Err(SwitchError::InvalidParticipant(String::new())),
    }
}
