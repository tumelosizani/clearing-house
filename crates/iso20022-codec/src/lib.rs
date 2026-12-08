pub mod camt029;
pub mod camt053;
pub mod camt056;
pub mod json;
pub mod pacs002;
pub mod pacs004;
pub mod pacs008;
pub mod pacs009;
pub mod pacs028;

pub use camt029::{
    CAMT_029_NAMESPACE, Camt029Document, CancellationStatusReason, CancellationTransactionStatus,
    InvestigationStatus6Choice, ResolutionOfInvestigationV14, UnderlyingTransaction35,
};
pub use camt053::{
    AccountStatement15, BankToCustomerStatementV14, CAMT_053_NAMESPACE, Camt053Document,
    CashBalance8, CreditDebitCode, GroupHeader116, ReportEntry16,
};
pub use camt056::{
    CAMT_056_NAMESPACE, Camt056Document, Case6, CaseAssignment6,
    FIToFIPaymentCancellationRequestV12, Party50Choice, PaymentCancellationReason6,
    PaymentCancellationTransaction, UnderlyingTransaction36,
};

pub use json::{
    AgentJson, AmountJson, Camt029Json, Camt056Json, CancellationReasonJson,
    CancellationTransactionJson, CancellationTxStatusJson, CaseAssignmentJson, CaseJson,
    CreditTransferTransactionJson, FiCreditTransferTransactionJson, GroupHeaderJson,
    InvestigationStatusJson, OriginalGroupJson, OriginalTransactionReferenceJson, Pacs002Json,
    Pacs004Json, Pacs008Json, Pacs009Json, Pacs028Json, PartyChoiceJson, PartyJson,
    PaymentIdentificationJson, PaymentReturnTransactionJson, RemittanceInformationJson,
    ReturnGroupHeaderJson, ReturnReasonJson, StatusGroupHeaderJson, StatusRequestGroupHeaderJson,
    StatusRequestOriginalGroupJson, StatusRequestTransactionJson, StatusTransactionInfoJson,
    UnderlyingCancellationJson, UnderlyingResolutionJson,
};
pub use pacs004::{
    OriginalGroupInformation, PACS_004_NAMESPACE, PACS_004_V14_NAMESPACE, Pacs004Document,
    Pacs004Version, PaymentReturnTransaction, PaymentReturnV14, ReturnGroupHeader,
    ReturnReasonChoice, ReturnReasonInformation,
};
pub use pacs008::{
    ActiveCurrencyAndAmount, AgentIdentifier, BranchAndFinancialInstitutionIdentification6,
    BranchAndFinancialInstitutionIdentification8, ChargeBearerType1Code,
    ClearingSystemMemberIdentification2, CreditTransferTransaction58, CreditTransferTransaction70,
    CreditTransferTransaction73, FIToFICustomerCreditTransferV11, FIToFICustomerCreditTransferV13,
    FIToFICustomerCreditTransferV14, FinancialInstitutionIdentification18,
    FinancialInstitutionIdentification23, GenericFinancialIdentification1, GroupHeader96,
    GroupHeader131, PACS_008_NAMESPACE, PACS_008_V11_NAMESPACE, PACS_008_V13_NAMESPACE, Pacs008,
    Pacs008Document, Pacs008TransactionRef, Pacs008V11Document, Pacs008V13Document, Pacs008Version,
    PartyIdentification135, PartyIdentification272, PaymentIdentification13,
    RemittanceInformation21, RemittanceInformation22, RemittanceInformation26,
    SettlementInstruction11, SettlementInstruction15, SettlementMethod1Code,
};
pub use pacs009::{
    CreditTransferTransaction79, FinancialInstitutionCreditTransferV13, PACS_009_NAMESPACE,
    Pacs009Document,
};
pub use pacs028::{
    FIToFIPaymentStatusRequestV07, OriginalTransactionReference, PACS_028_NAMESPACE,
    Pacs028Document, StatusRequestGroupHeader, StatusRequestOriginalGroup,
    StatusRequestTransaction,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;

/// Supported wire formats for ISO 20022 messages.
///
/// XML is the canonical interbank format; JSON provides an idiomatic camelCase
/// REST representation mapped to the same ISO 20022 domain types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageFormat {
    Xml,
    Json,
}

impl MessageFormat {
    /// Parses a `Content-Type` or `Accept` header value into a [`MessageFormat`].
    pub fn from_media_type(media_type: &str) -> Result<Self, CodecError> {
        let base = media_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        match base.as_str() {
            "application/xml" | "text/xml" => Ok(Self::Xml),
            "application/json" => Ok(Self::Json),
            _ => Err(CodecError::UnsupportedMediaType(media_type.to_string())),
        }
    }

    /// Returns the canonical MIME type for this format.
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Xml => "application/xml",
            Self::Json => "application/json",
        }
    }
}

/// Errors produced when parsing or serializing ISO 20022 payloads.
#[derive(Debug, Error)]
pub enum CodecError {
    #[error("XML deserialization error: {0}")]
    XmlDe(#[from] quick_xml::DeError),
    #[error("XML serialization error: {0}")]
    XmlSe(#[from] quick_xml::SeError),
    #[error("XML reader error: {0}")]
    XmlRead(#[from] quick_xml::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported media type: {0}")]
    UnsupportedMediaType(String),
    #[error("unsupported ISO 20022 message version: {0}")]
    UnsupportedVersion(String),
}

/// Decodes a `T` directly from XML or JSON.
pub fn decode<T: DeserializeOwned>(payload: &str, format: MessageFormat) -> Result<T, CodecError> {
    match format {
        MessageFormat::Xml => Ok(quick_xml::de::from_str(payload)?),
        MessageFormat::Json => Ok(serde_json::from_str(payload)?),
    }
}

/// Encodes a `T` directly to XML or JSON.
pub fn encode<T: Serialize>(msg: &T, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => Ok(quick_xml::se::to_string(msg)?),
        MessageFormat::Json => Ok(serde_json::to_string(msg)?),
    }
}

/// Decodes a `pacs.008.001.14` credit transfer from either canonical XML or camelCase JSON.
pub fn decode_pacs008(payload: &str, format: MessageFormat) -> Result<Pacs008Document, CodecError> {
    match format {
        MessageFormat::Xml => decode(payload, MessageFormat::Xml),
        MessageFormat::Json => {
            let dto: Pacs008Json = decode(payload, MessageFormat::Json)?;
            Ok(dto.into())
        }
    }
}

/// Decodes any supported `pacs.008` version (`.11`, `.13`, or `.14`) from canonical XML or camelCase JSON.
pub fn decode_pacs008_any(payload: &str, format: MessageFormat) -> Result<Pacs008, CodecError> {
    match format {
        MessageFormat::Xml => {
            let version = match detect_xml_namespace(payload)? {
                Some(ns) => {
                    Pacs008Version::from_namespace(&ns).ok_or(CodecError::UnsupportedVersion(ns))?
                }
                None => Pacs008Version::V14,
            };
            Ok(Pacs008 {
                version,
                document: decode(payload, MessageFormat::Xml)?,
            })
        }
        MessageFormat::Json => {
            let dto: Pacs008Json = decode(payload, MessageFormat::Json)?;
            dto.try_into()
        }
    }
}

fn detect_xml_namespace(payload: &str) -> Result<Option<String>, CodecError> {
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_str(payload);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) | Event::Empty(e) => {
                for attr in e.attributes() {
                    let attr = attr.map_err(quick_xml::Error::from)?;
                    if attr.key.as_ref() == "xmlns" {
                        let ns = attr
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                            .into_owned();
                        return Ok(Some(ns));
                    }
                }
                return Ok(None);
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
        buf.clear();
    }
}

/// Encodes any supported `pacs.008` version (`.11`, `.13`, or `.14`) into canonical XML or camelCase JSON.
pub fn encode_pacs008(msg: &Pacs008, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => {
            if msg.document.xmlns.is_some() {
                encode(&msg.document, MessageFormat::Xml)
            } else {
                let mut doc = msg.document.clone();
                doc.xmlns = Some(msg.version().namespace().to_string());
                encode(&doc, MessageFormat::Xml)
            }
        }
        MessageFormat::Json => encode(&Pacs008Json::from(msg.clone()), MessageFormat::Json),
    }
}

/// Encodes a `pacs.002` status report into either XML or camelCase JSON.
pub fn encode_pacs002(report: &Pacs002, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => encode(report, MessageFormat::Xml),
        MessageFormat::Json => encode(&Pacs002Json::from(report), MessageFormat::Json),
    }
}

/// Decodes a `pacs.004` payment return (`.001.14` or `.001.15`) from either canonical XML or camelCase JSON.
pub fn decode_pacs004(payload: &str, format: MessageFormat) -> Result<Pacs004Document, CodecError> {
    match format {
        MessageFormat::Xml => {
            if let Some(ns) = detect_xml_namespace(payload)?
                && Pacs004Version::from_namespace(&ns).is_none()
            {
                return Err(CodecError::UnsupportedVersion(ns));
            }
            decode(payload, MessageFormat::Xml)
        }
        MessageFormat::Json => {
            let dto: Pacs004Json = decode(payload, MessageFormat::Json)?;
            if let Some(ref version) = dto.message_version
                && Pacs004Version::from_message_name(version).is_none()
            {
                return Err(CodecError::UnsupportedVersion(version.clone()));
            }
            Ok(dto.into())
        }
    }
}

/// Encodes a `pacs.004` payment return into either canonical XML or camelCase JSON.
pub fn encode_pacs004(doc: &Pacs004Document, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => {
            if doc.xmlns.is_some() {
                encode(doc, MessageFormat::Xml)
            } else {
                let mut doc = doc.clone();
                doc.xmlns = Some(PACS_004_NAMESPACE.to_string());
                encode(&doc, MessageFormat::Xml)
            }
        }
        MessageFormat::Json => encode(&Pacs004Json::from(doc.clone()), MessageFormat::Json),
    }
}

/// Decodes a `pacs.028.001.07` payment status request from either canonical XML or camelCase JSON.
pub fn decode_pacs028(payload: &str, format: MessageFormat) -> Result<Pacs028Document, CodecError> {
    match format {
        MessageFormat::Xml => {
            if let Some(ns) = detect_xml_namespace(payload)?
                && ns != PACS_028_NAMESPACE
            {
                return Err(CodecError::UnsupportedVersion(ns));
            }
            decode(payload, MessageFormat::Xml)
        }
        MessageFormat::Json => {
            let dto: Pacs028Json = decode(payload, MessageFormat::Json)?;
            Ok(dto.into())
        }
    }
}

/// Encodes a `pacs.028.001.07` payment status request into either canonical XML or camelCase JSON.
pub fn encode_pacs028(doc: &Pacs028Document, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => encode(doc, MessageFormat::Xml),
        MessageFormat::Json => encode(&Pacs028Json::from(doc.clone()), MessageFormat::Json),
    }
}

/// Decodes a `camt.056.001.12` payment cancellation request from XML or camelCase JSON.
pub fn decode_camt056(payload: &str, format: MessageFormat) -> Result<Camt056Document, CodecError> {
    match format {
        MessageFormat::Xml => {
            if let Some(ns) = detect_xml_namespace(payload)?
                && ns != CAMT_056_NAMESPACE
            {
                return Err(CodecError::UnsupportedVersion(ns));
            }
            decode(payload, MessageFormat::Xml)
        }
        MessageFormat::Json => {
            let dto: Camt056Json = decode(payload, MessageFormat::Json)?;
            Ok(dto.into())
        }
    }
}

/// Encodes a `camt.056.001.12` payment cancellation request into XML or camelCase JSON.
pub fn encode_camt056(doc: &Camt056Document, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => encode(doc, MessageFormat::Xml),
        MessageFormat::Json => encode(&Camt056Json::from(doc.clone()), MessageFormat::Json),
    }
}

/// Decodes a `camt.029.001.14` resolution of investigation from XML or camelCase JSON.
pub fn decode_camt029(payload: &str, format: MessageFormat) -> Result<Camt029Document, CodecError> {
    match format {
        MessageFormat::Xml => {
            if let Some(ns) = detect_xml_namespace(payload)?
                && ns != CAMT_029_NAMESPACE
            {
                return Err(CodecError::UnsupportedVersion(ns));
            }
            decode(payload, MessageFormat::Xml)
        }
        MessageFormat::Json => {
            let dto: Camt029Json = decode(payload, MessageFormat::Json)?;
            Ok(dto.into())
        }
    }
}

/// Encodes a `camt.029.001.14` resolution of investigation into XML or camelCase JSON.
pub fn encode_camt029(doc: &Camt029Document, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => encode(doc, MessageFormat::Xml),
        MessageFormat::Json => encode(&Camt029Json::from(doc.clone()), MessageFormat::Json),
    }
}

/// Decodes a `pacs.009.001.13` FI credit transfer from XML or camelCase JSON.
pub fn decode_pacs009(payload: &str, format: MessageFormat) -> Result<Pacs009Document, CodecError> {
    match format {
        MessageFormat::Xml => {
            if let Some(ns) = detect_xml_namespace(payload)?
                && ns != PACS_009_NAMESPACE
            {
                return Err(CodecError::UnsupportedVersion(ns));
            }
            decode(payload, MessageFormat::Xml)
        }
        MessageFormat::Json => {
            let dto: Pacs009Json = decode(payload, MessageFormat::Json)?;
            Ok(dto.into())
        }
    }
}

/// Encodes a `pacs.009.001.13` FI credit transfer into XML or camelCase JSON.
pub fn encode_pacs009(doc: &Pacs009Document, format: MessageFormat) -> Result<String, CodecError> {
    match format {
        MessageFormat::Xml => encode(doc, MessageFormat::Xml),
        MessageFormat::Json => encode(&Pacs009Json::from(doc.clone()), MessageFormat::Json),
    }
}

/// Decodes a `camt.053.001.14` bank-to-customer statement from XML or JSON.
pub fn decode_camt053(payload: &str, format: MessageFormat) -> Result<Camt053Document, CodecError> {
    if format == MessageFormat::Xml
        && let Some(ns) = detect_xml_namespace(payload)?
        && ns != CAMT_053_NAMESPACE
    {
        return Err(CodecError::UnsupportedVersion(ns));
    }
    decode(payload, format)
}

/// Encodes a `camt.053.001.14` bank-to-customer statement to XML or JSON.
pub fn encode_camt053(doc: &Camt053Document, format: MessageFormat) -> Result<String, CodecError> {
    encode(doc, format)
}

/// ISO 20022 `pacs.002` transaction status codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransactionStatus {
    /// AcceptedCustomerProfile (`ACCP`): payment accepted for clearing / reserved.
    #[serde(rename = "ACCP")]
    AcceptedCustomerProfile,
    /// AcceptedSettlementCompleted (`ACSC`): settlement or return completed.
    #[serde(rename = "ACSC")]
    AcceptedSettlementCompleted,
    /// Rejected (`RJCT`): payment or return rejected.
    #[serde(rename = "RJCT")]
    Rejected,
}

/// Minimal `pacs.002` FI-to-FI Payment Status Report skeleton.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pacs002 {
    pub msg_id: String,
    pub original_end_to_end_id: String,
    pub status: TransactionStatus,
    pub reason_code: Option<String>,
}

/// Minimal `pacs.004` Payment Return skeleton.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pacs004 {
    pub msg_id: String,
    pub original_end_to_end_id: String,
    pub return_reason_code: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn sample_pacs008_doc() -> Pacs008Document {
        Pacs008Document {
            xmlns: Some(PACS_008_NAMESPACE.to_string()),
            fi_to_fi_cstmr_cdt_trf: FIToFICustomerCreditTransferV14 {
                grp_hdr: GroupHeader131 {
                    msg_id: "MSG-001".to_string(),
                    cre_dt_tm: "2026-11-27T17:00:00Z".to_string(),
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
                        end_to_end_id: "E2E-001".to_string(),
                        tx_id: None,
                        uetr: None,
                    },
                    intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
                        ccy: "USD".to_string(),
                        value: Decimal::new(15000, 2),
                    },
                    chrg_br: ChargeBearerType1Code::SLEV,
                    dbtr: PartyIdentification272 {
                        nm: Some("Alice".to_string()),
                    },
                    dbtr_acct: None,
                    dbtr_agt: BranchAndFinancialInstitutionIdentification8 {
                        fin_instn_id: FinancialInstitutionIdentification23 {
                            bicfi: Some("BANKUS33".to_string()),
                            clr_sys_mmb_id: None,
                            nm: None,
                            othr: None,
                        },
                    },
                    cdtr_agt: BranchAndFinancialInstitutionIdentification8 {
                        fin_instn_id: FinancialInstitutionIdentification23 {
                            bicfi: Some("BANKGB2L".to_string()),
                            clr_sys_mmb_id: None,
                            nm: None,
                            othr: None,
                        },
                    },
                    cdtr: PartyIdentification272 {
                        nm: Some("Bob".to_string()),
                    },
                    cdtr_acct: None,
                    rmt_inf: None,
                }],
            },
        }
    }

    #[test]
    fn pacs008_v14_xml_roundtrip() {
        let doc = sample_pacs008_doc();
        let xml = encode(&doc, MessageFormat::Xml).expect("encode XML");
        let decoded = decode_pacs008(&xml, MessageFormat::Xml).expect("decode XML");
        assert_eq!(doc, decoded);

        let any = decode_pacs008_any(&xml, MessageFormat::Xml).expect("decode any XML");
        assert_eq!(any.version(), Pacs008Version::V14);
    }

    #[test]
    fn pacs008_all_versions_xml_and_json_roundtrip() {
        let base = sample_pacs008_doc();
        for &(version, message_name, namespace) in Pacs008Version::ALL {
            let mut doc = base.clone();
            doc.xmlns = Some(namespace.to_string());
            let expected = Pacs008 {
                version,
                document: doc.clone(),
            };

            let xml = encode(&doc, MessageFormat::Xml).expect("encode XML");
            let decoded_xml = decode_pacs008_any(&xml, MessageFormat::Xml).expect("decode XML");
            assert_eq!(decoded_xml.version(), version);
            assert_eq!(decoded_xml, expected);

            let json_dto = Pacs008Json::from(expected.clone());
            assert_eq!(json_dto.message_version.as_deref(), Some(message_name));
            let json_str = encode(&json_dto, MessageFormat::Json).expect("encode JSON");
            let decoded_json =
                decode_pacs008_any(&json_str, MessageFormat::Json).expect("decode JSON");
            assert_eq!(decoded_json.version(), version);
            assert_eq!(decoded_json, expected);
        }
    }

    #[test]
    fn pacs008_rejects_unsupported_version() {
        let xml = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08"></Document>"#;
        let err = decode_pacs008_any(xml, MessageFormat::Xml).unwrap_err();
        assert!(matches!(err, CodecError::UnsupportedVersion(_)));

        let json = r#"{"messageVersion":"pacs.008.001.08","groupHeader":{"messageIdentification":"M1","creationDateTime":"2026-11-27T17:00:00Z","numberOfTransactions":"1","settlementMethod":"CLRG"},"creditTransferTransaction":[]}"#;
        let err = decode_pacs008_any(json, MessageFormat::Json).unwrap_err();
        assert!(matches!(err, CodecError::UnsupportedVersion(_)));
    }

    #[test]
    fn pacs008_json_dto_roundtrip_and_conversion() {
        let doc = sample_pacs008_doc();
        let json_dto = Pacs008Json::from(doc.clone());
        let json_str = encode(&json_dto, MessageFormat::Json).expect("encode JSON");

        // Verify camelCase keys are used in JSON
        assert!(json_str.contains("\"groupHeader\""));
        assert!(json_str.contains("\"creditTransferTransaction\""));
        assert!(json_str.contains("\"settlementAmount\""));

        let decoded_doc = decode_pacs008(&json_str, MessageFormat::Json).expect("decode JSON");
        assert_eq!(doc, decoded_doc);
    }

    #[test]
    fn pacs002_encodes_in_xml_and_json() {
        let report = Pacs002 {
            msg_id: "STS-MSG-001".to_string(),
            original_end_to_end_id: "E2E-001".to_string(),
            status: TransactionStatus::AcceptedCustomerProfile,
            reason_code: None,
        };

        let xml = encode_pacs002(&report, MessageFormat::Xml).expect("encode pacs.002 XML");
        assert!(xml.contains("<status>ACCP</status>"));

        let json = encode_pacs002(&report, MessageFormat::Json).expect("encode pacs.002 JSON");
        assert!(json.contains("\"transactionStatus\":\"ACCP\""));
        assert!(json.contains("\"originalEndToEndIdentification\":\"E2E-001\""));
    }

    #[test]
    fn pacs004_xml_and_json_roundtrip() {
        let doc = Pacs004Document {
            xmlns: Some(PACS_004_NAMESPACE.to_string()),
            pmt_rtr: PaymentReturnV14 {
                grp_hdr: ReturnGroupHeader {
                    msg_id: "RTR-MSG-001".to_string(),
                    cre_dt_tm: "2026-11-28T19:00:00Z".to_string(),
                    nb_of_txs: "1".to_string(),
                    sttlm_inf: SettlementInstruction15 {
                        sttlm_mtd: SettlementMethod1Code::CLRG,
                        clr_sys: None,
                    },
                },
                tx_inf: vec![PaymentReturnTransaction {
                    rtr_id: Some("RTR-001".to_string()),
                    orgnl_grp_inf: Some(OriginalGroupInformation {
                        orgnl_msg_id: "MSG-001".to_string(),
                        orgnl_msg_nm_id: "pacs.008.001.14".to_string(),
                    }),
                    orgnl_end_to_end_id: "E2E-001".to_string(),
                    orgnl_tx_id: None,
                    orgnl_uetr: None,
                    rtrd_intr_bk_sttlm_amt: ActiveCurrencyAndAmount {
                        ccy: "USD".to_string(),
                        value: Decimal::new(15000, 2),
                    },
                    rtr_rsn_inf: vec![ReturnReasonInformation {
                        rsn: ReturnReasonChoice {
                            cd: Some("AC04".to_string()),
                            prtry: None,
                        },
                    }],
                    dbtr_agt: Some(BranchAndFinancialInstitutionIdentification8 {
                        fin_instn_id: FinancialInstitutionIdentification23 {
                            bicfi: Some("BANKUS33".to_string()),
                            clr_sys_mmb_id: None,
                            nm: None,
                            othr: None,
                        },
                    }),
                    cdtr_agt: Some(BranchAndFinancialInstitutionIdentification8 {
                        fin_instn_id: FinancialInstitutionIdentification23 {
                            bicfi: Some("BANKGB2L".to_string()),
                            clr_sys_mmb_id: None,
                            nm: None,
                            othr: None,
                        },
                    }),
                }],
            },
        };

        let xml = encode_pacs004(&doc, MessageFormat::Xml).expect("encode pacs.004 XML");
        let decoded_xml = decode_pacs004(&xml, MessageFormat::Xml).expect("decode pacs.004 XML");
        assert_eq!(doc, decoded_xml);

        let json = encode_pacs004(&doc, MessageFormat::Json).expect("encode pacs.004 JSON");
        assert!(json.contains("\"returnedInterbankSettlementAmount\""));
        assert!(json.contains("\"originalEndToEndIdentification\":\"E2E-001\""));
        let decoded_json =
            decode_pacs004(&json, MessageFormat::Json).expect("decode pacs.004 JSON");
        assert_eq!(doc, decoded_json);
    }

    #[test]
    fn pacs004_rejects_unsupported_namespace() {
        let xml = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.004.001.09"></Document>"#;
        let err = decode_pacs004(xml, MessageFormat::Xml).unwrap_err();
        assert!(matches!(err, CodecError::UnsupportedVersion(_)));
    }

    #[test]
    fn pacs004_v14_and_v15_xml_and_json_roundtrip() {
        let xml_v14 = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.004.001.14">
          <PmtRtr>
            <GrpHdr>
              <MsgId>RTR-14</MsgId>
              <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
              <NbOfTxs>1</NbOfTxs>
              <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
            </GrpHdr>
            <TxInf>
              <OrgnlEndToEndId>E2E-14</OrgnlEndToEndId>
              <RtrdIntrBkSttlmAmt Ccy="ZAR">100.00</RtrdIntrBkSttlmAmt>
            </TxInf>
          </PmtRtr>
        </Document>"#;
        let doc14 = decode_pacs004(xml_v14, MessageFormat::Xml).expect("decode v14 XML");
        assert_eq!(doc14.version(), Pacs004Version::V14);
        let json14 = encode_pacs004(&doc14, MessageFormat::Json).expect("encode v14 JSON");
        assert!(json14.contains("\"messageVersion\":\"pacs.004.001.14\""));
        let decoded14 = decode_pacs004(&json14, MessageFormat::Json).expect("decode v14 JSON");
        assert_eq!(decoded14.version(), Pacs004Version::V14);

        let xml_v15 = xml_v14.replace("pacs.004.001.14", "pacs.004.001.15");
        let doc15 = decode_pacs004(&xml_v15, MessageFormat::Xml).expect("decode v15 XML");
        assert_eq!(doc15.version(), Pacs004Version::V15);
        let json15 = encode_pacs004(&doc15, MessageFormat::Json).expect("encode v15 JSON");
        assert!(json15.contains("\"messageVersion\":\"pacs.004.001.15\""));
    }

    #[test]
    fn camt053_xml_and_json_roundtrip() {
        let doc = camt053::build_statement(
            "STMT-MSG-1".into(),
            "BATCH-1-BANKUS33".into(),
            "2026-11-28T19:30:00Z".into(),
            "BANKUS33".into(),
            "USD".into(),
            Decimal::new(10000, 2),
            Decimal::new(7000, 2),
            Decimal::new(-3000, 2),
        );
        let xml = encode_camt053(&doc, MessageFormat::Xml).expect("encode camt.053 XML");
        assert!(xml.contains("<BkToCstmrStmt>"));
        assert!(xml.contains("<Cd>OPBD</Cd>"));
        assert!(xml.contains("<Cd>CLBD</Cd>"));
        let decoded_xml = decode_camt053(&xml, MessageFormat::Xml).expect("decode camt.053 XML");
        assert_eq!(doc, decoded_xml);

        let json = encode_camt053(&doc, MessageFormat::Json).expect("encode camt.053 JSON");
        let decoded_json =
            decode_camt053(&json, MessageFormat::Json).expect("decode camt.053 JSON");
        assert_eq!(doc, decoded_json);
    }

    #[test]
    fn parses_media_types() {
        assert_eq!(
            MessageFormat::from_media_type("application/xml; charset=utf-8").unwrap(),
            MessageFormat::Xml
        );
        assert_eq!(
            MessageFormat::from_media_type("text/xml").unwrap(),
            MessageFormat::Xml
        );
        assert_eq!(
            MessageFormat::from_media_type("application/json").unwrap(),
            MessageFormat::Json
        );
        assert!(MessageFormat::from_media_type("text/plain").is_err());
    }

    #[test]
    fn pacs008_json_to_canonical_xml_roundtrip() {
        let doc = Pacs008 {
            version: Pacs008Version::V14,
            document: sample_pacs008_doc(),
        };
        let json = encode_pacs008(&doc, MessageFormat::Json).expect("encode pacs.008 JSON");
        let from_json = decode_pacs008_any(&json, MessageFormat::Json).expect("decode JSON");
        let canonical_xml =
            encode_pacs008(&from_json, MessageFormat::Xml).expect("encode canonical XML");
        assert!(canonical_xml.contains(PACS_008_NAMESPACE));
        let from_xml =
            decode_pacs008_any(&canonical_xml, MessageFormat::Xml).expect("decode canonical XML");
        assert_eq!(
            from_json.group_header().msg_id,
            from_xml.group_header().msg_id
        );
        assert_eq!(
            from_json.first_transaction().unwrap().pmt_id.end_to_end_id,
            from_xml.first_transaction().unwrap().pmt_id.end_to_end_id
        );
    }

    #[test]
    fn pacs008_non_bic_clr_sys_mmb_id_and_othr_roundtrip() {
        let xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14">
          <FIToFICstmrCdtTrf>
            <GrpHdr>
              <MsgId>MSG-NB-1</MsgId>
              <CreDtTm>2026-11-29T12:00:00Z</CreDtTm>
              <NbOfTxs>1</NbOfTxs>
              <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
            </GrpHdr>
            <CdtTrfTxInf>
              <PmtId><EndToEndId>E2E-NB-1</EndToEndId></PmtId>
              <IntrBkSttlmAmt Ccy="ZAR">250.00</IntrBkSttlmAmt>
              <ChrgBr>SLEV</ChrgBr>
              <Dbtr><Nm>Alice</Nm></Dbtr>
              <DbtrAgt><FinInstnId><ClrSysMmbId><MmbId>FINTECH01</MmbId></ClrSysMmbId></FinInstnId></DbtrAgt>
              <CdtrAgt><FinInstnId><Othr><Id>WALLETZA1</Id></Othr></FinInstnId></CdtrAgt>
              <Cdtr><Nm>Bob</Nm></Cdtr>
            </CdtTrfTxInf>
          </FIToFICstmrCdtTrf>
        </Document>"#;

        let parsed = decode_pacs008_any(xml, MessageFormat::Xml).unwrap();
        let tx = parsed.first_transaction().unwrap();
        assert_eq!(
            tx.dbtr_agt.fin_instn_id.agent_identifier(),
            Some(AgentIdentifier::MemberId("FINTECH01"))
        );
        assert_eq!(
            tx.cdtr_agt.fin_instn_id.agent_identifier(),
            Some(AgentIdentifier::Other("WALLETZA1"))
        );

        let json = encode_pacs008(&parsed, MessageFormat::Json).unwrap();
        let reparsed = decode_pacs008_any(&json, MessageFormat::Json).unwrap();
        let tx2 = reparsed.first_transaction().unwrap();
        assert_eq!(
            tx2.dbtr_agt.fin_instn_id.participant_id(),
            Some("FINTECH01")
        );
        assert_eq!(
            tx2.cdtr_agt.fin_instn_id.participant_id(),
            Some("WALLETZA1")
        );
    }

    #[test]
    fn pacs028_xml_and_json_roundtrip() {
        let xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07">
          <FIToFIPmtStsReq>
            <GrpHdr>
              <MsgId>STSREQ-1</MsgId>
              <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
              <InstgAgt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></InstgAgt>
            </GrpHdr>
            <TxInf>
              <StsReqId>REQ-1</StsReqId>
              <OrgnlEndToEndId>E2E-1</OrgnlEndToEndId>
              <OrgnlTxRef>
                <DbtrAgt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></DbtrAgt>
                <CdtrAgt><FinInstnId><BICFI>ABSAZAJJ</BICFI></FinInstnId></CdtrAgt>
              </OrgnlTxRef>
            </TxInf>
          </FIToFIPmtStsReq>
        </Document>"#;

        let doc = decode_pacs028(xml, MessageFormat::Xml).expect("decode pacs.028 XML");
        assert_eq!(doc.group_header().msg_id, "STSREQ-1");
        assert_eq!(doc.transaction_count(), 1);
        let tx = doc.first_transaction().unwrap();
        assert_eq!(tx.orgnl_end_to_end_id.as_deref(), Some("E2E-1"));
        assert_eq!(
            doc.resolve_debtor_agent(tx)
                .and_then(|a| a.participant_id()),
            Some("FIRNZAJJ")
        );

        let json = encode_pacs028(&doc, MessageFormat::Json).expect("encode pacs.028 JSON");
        let from_json = decode_pacs028(&json, MessageFormat::Json).expect("decode pacs.028 JSON");
        assert_eq!(from_json.group_header().msg_id, "STSREQ-1");
        assert_eq!(
            from_json
                .first_transaction()
                .unwrap()
                .orgnl_end_to_end_id
                .as_deref(),
            Some("E2E-1")
        );
    }

    #[test]
    fn pacs028_rejects_unsupported_namespace() {
        let xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.01">
          <FIToFIPmtStsReq>
            <GrpHdr>
              <MsgId>STSREQ-1</MsgId>
              <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
            </GrpHdr>
          </FIToFIPmtStsReq>
        </Document>"#;

        let err = decode_pacs028(xml, MessageFormat::Xml).unwrap_err();
        assert!(matches!(err, CodecError::UnsupportedVersion(_)));
    }

    #[test]
    fn camt056_and_camt029_xml_and_json_roundtrip() {
        let camt056_xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.056.001.12">
          <FIToFIPmtCxlReq>
            <Assgnmt>
              <Id>ASSGN-1</Id>
              <Assgnr><Agt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></Agt></Assgnr>
              <Assgne><Agt><FinInstnId><BICFI>ABSAZAJJ</BICFI></FinInstnId></Agt></Assgne>
              <CreDtTm>2026-11-29T18:15:00Z</CreDtTm>
            </Assgnmt>
            <Case>
              <Id>CASE-1</Id>
              <Cretr><Agt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></Agt></Cretr>
            </Case>
            <Undrlyg>
              <TxInf>
                <CxlId>CXL-1</CxlId>
                <OrgnlEndToEndId>E2E-1</OrgnlEndToEndId>
                <CxlRsnInf><Rsn><Cd>FRAD</Cd></Rsn></CxlRsnInf>
              </TxInf>
            </Undrlyg>
          </FIToFIPmtCxlReq>
        </Document>"#;
        let doc56 = decode_camt056(camt056_xml, MessageFormat::Xml).expect("decode camt.056 XML");
        assert_eq!(doc56.transaction_count(), 1);
        assert_eq!(
            doc56.first_transaction().unwrap().primary_reason_code(),
            Some("FRAD")
        );
        let json56 = encode_camt056(&doc56, MessageFormat::Json).expect("encode camt.056 JSON");
        let reparsed56 =
            decode_camt056(&json56, MessageFormat::Json).expect("decode camt.056 JSON");
        assert_eq!(reparsed56.assignment().id, "ASSGN-1");

        let camt029_xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.029.001.14">
          <RsltnOfInvstgtn>
            <Assgnmt>
              <Id>RES-1</Id>
              <Assgnr><Agt><FinInstnId><BICFI>ABSAZAJJ</BICFI></FinInstnId></Agt></Assgnr>
              <Assgne><Agt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></Agt></Assgne>
              <CreDtTm>2026-11-29T18:16:00Z</CreDtTm>
            </Assgnmt>
            <RslvdCase>
              <Id>CASE-1</Id>
              <Cretr><Agt><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></Agt></Cretr>
            </RslvdCase>
            <Sts><Conf>CNCL</Conf></Sts>
          </RsltnOfInvstgtn>
        </Document>"#;
        let doc29 = decode_camt029(camt029_xml, MessageFormat::Xml).expect("decode camt.029 XML");
        assert_eq!(doc29.confirmation(), Some("CNCL"));
        assert_eq!(doc29.case_id(), Some("CASE-1"));
        let json29 = encode_camt029(&doc29, MessageFormat::Json).expect("encode camt.029 JSON");
        let reparsed29 =
            decode_camt029(&json29, MessageFormat::Json).expect("decode camt.029 JSON");
        assert_eq!(reparsed29.confirmation(), Some("CNCL"));
    }

    #[test]
    fn pacs009_xml_and_json_roundtrip() {
        let xml = r#"
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.009.001.13">
          <FICdtTrf>
            <GrpHdr>
              <MsgId>FI-1</MsgId>
              <CreDtTm>2026-11-29T18:20:00Z</CreDtTm>
              <NbOfTxs>1</NbOfTxs>
              <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
            </GrpHdr>
            <CdtTrfTxInf>
              <PmtId><EndToEndId>E2E-FI-1</EndToEndId></PmtId>
              <IntrBkSttlmAmt Ccy="ZAR">5000.00</IntrBkSttlmAmt>
              <Dbtr><FinInstnId><BICFI>FIRNZAJJ</BICFI></FinInstnId></Dbtr>
              <Cdtr><FinInstnId><BICFI>ABSAZAJJ</BICFI></FinInstnId></Cdtr>
            </CdtTrfTxInf>
          </FICdtTrf>
        </Document>"#;
        let doc = decode_pacs009(xml, MessageFormat::Xml).expect("decode pacs.009 XML");
        assert_eq!(doc.group_header().msg_id, "FI-1");
        let json = encode_pacs009(&doc, MessageFormat::Json).expect("encode pacs.009 JSON");
        let reparsed = decode_pacs009(&json, MessageFormat::Json).expect("decode pacs.009 JSON");
        assert_eq!(
            reparsed.first_transaction().unwrap().pmt_id.end_to_end_id,
            "E2E-FI-1"
        );
    }
}
