use std::env;
use std::fmt::Write as _;
use std::sync::Arc;

use iso20022_codec::{
    Camt029Document, Camt056Document, CodecError, MessageFormat, Pacs004Document, Pacs008,
    Pacs009Document, encode_camt029, encode_camt056, encode_pacs004, encode_pacs008,
    encode_pacs009,
};
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, PutMode, PutPayload};
use sha2::{Digest, Sha256};
use switch_domain::PaymentKey;
use switch_postgres::{ArchiveStore, MessageArchiveRecord, StorageError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("S3 configuration error: {0}")]
    Config(#[from] object_store::Error),
    #[error("codec error during canonical XML encoding: {0}")]
    Codec(#[from] CodecError),
    #[error("invalid JSON payload for archive: {0}")]
    Json(#[from] serde_json::Error),
    #[error("missing required field for archive key: {0}")]
    MissingField(&'static str),
    #[error("database archive error: {0}")]
    Storage(#[from] StorageError),
}

/// Archives canonical ISO 20022 XML payloads to S3/RustFS and indexes metadata in PostgreSQL.
#[derive(Clone)]
pub struct MessageArchiver {
    store: Arc<dyn ObjectStore>,
    bucket: String,
    clearing: ArchiveStore,
    required: bool,
}

impl MessageArchiver {
    /// Builds a [`MessageArchiver`] from environment variables when `S3_ENDPOINT` is set.
    pub fn from_env(clearing: ArchiveStore) -> Result<Option<Self>, ArchiveError> {
        let Ok(endpoint) = env::var("S3_ENDPOINT") else {
            return Ok(None);
        };
        let endpoint = endpoint.trim().to_string();
        if endpoint.is_empty() {
            return Ok(None);
        }

        let bucket = env::var("S3_BUCKET")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "clearing-archive".to_string());
        let region = env::var("S3_REGION")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "us-east-1".to_string());
        let access_key = env::var("S3_ACCESS_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "rustfsadmin".to_string());
        let secret_key = env::var("S3_SECRET_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "rustfsadmin".to_string());
        let required = env::var("S3_ARCHIVE_REQUIRED")
            .map(|v| !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);

        let store = AmazonS3Builder::new()
            .with_endpoint(&endpoint)
            .with_bucket_name(&bucket)
            .with_region(&region)
            .with_access_key_id(&access_key)
            .with_secret_access_key(&secret_key)
            .with_virtual_hosted_style_request(false)
            .with_allow_http(endpoint.starts_with("http://"))
            .build()?;

        tracing::info!(
            %endpoint,
            %bucket,
            required,
            "S3 canonical XML archive enabled"
        );

        Ok(Some(Self {
            store: Arc::new(store),
            bucket,
            clearing,
            required,
        }))
    }

    pub const fn is_required(&self) -> bool {
        self.required
    }

    /// Archives a `pacs.008` submission (converting JSON to canonical XML when needed).
    pub async fn archive_pacs008(
        &self,
        doc: &Pacs008,
        inbound: MessageFormat,
        raw_body: &str,
    ) -> Result<(), ArchiveError> {
        let tx = doc
            .first_transaction()
            .ok_or(ArchiveError::MissingField("CdtTrfTxInf"))?;
        let debtor = tx
            .dbtr_agt
            .fin_instn_id
            .bicfi
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or(ArchiveError::MissingField("DbtrAgt.BICFI"))?;
        let end_to_end_id = tx.pmt_id.end_to_end_id.as_str();
        let message_id = doc.group_header().msg_id.as_str();

        let canonical_xml = match inbound {
            MessageFormat::Xml => raw_body.to_string(),
            MessageFormat::Json => encode_pacs008(doc, MessageFormat::Xml)?,
        };

        self.archive_record(
            "pacs.008",
            debtor,
            end_to_end_id,
            message_id,
            inbound,
            raw_body,
            &canonical_xml,
        )
        .await
    }

    /// Archives a `pacs.004` payment return (converting JSON to canonical XML when needed).
    pub async fn archive_pacs004(
        &self,
        doc: &Pacs004Document,
        inbound: MessageFormat,
        raw_body: &str,
    ) -> Result<(), ArchiveError> {
        let tx = doc
            .first_transaction()
            .ok_or(ArchiveError::MissingField("TxInf"))?;
        let debtor = tx
            .dbtr_agt
            .as_ref()
            .and_then(|agent| agent.fin_instn_id.bicfi.as_deref())
            .filter(|s| !s.is_empty())
            .ok_or(ArchiveError::MissingField("DbtrAgt.BICFI"))?;
        let end_to_end_id = tx.orgnl_end_to_end_id.as_str();
        let message_id = doc.group_header().msg_id.as_str();

        let canonical_xml = match inbound {
            MessageFormat::Xml => raw_body.to_string(),
            MessageFormat::Json => encode_pacs004(doc, MessageFormat::Xml)?,
        };

        self.archive_record(
            "pacs.004",
            debtor,
            end_to_end_id,
            message_id,
            inbound,
            raw_body,
            &canonical_xml,
        )
        .await
    }

    /// Archives a `pacs.009` FI credit transfer (converting JSON to canonical XML when needed).
    pub async fn archive_pacs009(
        &self,
        doc: &Pacs009Document,
        inbound: MessageFormat,
        raw_body: &str,
    ) -> Result<(), ArchiveError> {
        let tx = doc
            .first_transaction()
            .ok_or(ArchiveError::MissingField("CdtTrfTxInf"))?;
        let debtor = tx
            .dbtr_agt
            .as_ref()
            .unwrap_or(&tx.dbtr)
            .fin_instn_id
            .participant_id()
            .filter(|s| !s.is_empty())
            .ok_or(ArchiveError::MissingField("Dbtr"))?;
        let end_to_end_id = tx.pmt_id.end_to_end_id.as_str();
        let message_id = doc.group_header().msg_id.as_str();

        let canonical_xml = match inbound {
            MessageFormat::Xml => raw_body.to_string(),
            MessageFormat::Json => encode_pacs009(doc, MessageFormat::Xml)?,
        };

        self.archive_record(
            "pacs.009",
            debtor,
            end_to_end_id,
            message_id,
            inbound,
            raw_body,
            &canonical_xml,
        )
        .await
    }

    /// Archives a `camt.056` payment cancellation request.
    pub async fn archive_camt056(
        &self,
        doc: &Camt056Document,
        key: &PaymentKey,
        inbound: MessageFormat,
        raw_body: &str,
    ) -> Result<(), ArchiveError> {
        let canonical_xml = match inbound {
            MessageFormat::Xml => raw_body.to_string(),
            MessageFormat::Json => encode_camt056(doc, MessageFormat::Xml)?,
        };

        self.archive_record(
            "camt.056",
            key.debtor.as_str(),
            &key.end_to_end_id.0,
            doc.assignment().id.as_str(),
            inbound,
            raw_body,
            &canonical_xml,
        )
        .await
    }

    /// Archives a `camt.029` resolution of investigation.
    pub async fn archive_camt029(
        &self,
        doc: &Camt029Document,
        key: &PaymentKey,
        inbound: MessageFormat,
        raw_body: &str,
    ) -> Result<(), ArchiveError> {
        let canonical_xml = match inbound {
            MessageFormat::Xml => raw_body.to_string(),
            MessageFormat::Json => encode_camt029(doc, MessageFormat::Xml)?,
        };

        self.archive_record(
            "camt.029",
            key.debtor.as_str(),
            &key.end_to_end_id.0,
            doc.assignment().id.as_str(),
            inbound,
            raw_body,
            &canonical_xml,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn archive_record(
        &self,
        message_type: &str,
        debtor: &str,
        end_to_end_id: &str,
        message_id: &str,
        inbound: MessageFormat,
        raw_body: &str,
        canonical_xml: &str,
    ) -> Result<(), ArchiveError> {
        let (xml_blob_uri, xml_sha256) = put_canonical_xml(
            self.store.as_ref(),
            &self.bucket,
            message_type,
            debtor,
            end_to_end_id,
            canonical_xml,
        )
        .await?;

        let payload_json = match inbound {
            MessageFormat::Json => Some(serde_json::from_str(raw_body)?),
            MessageFormat::Xml => None,
        };

        let record = MessageArchiveRecord {
            debtor: debtor.to_string(),
            end_to_end_id: end_to_end_id.to_string(),
            message_id: message_id.to_string(),
            message_type: message_type.to_string(),
            inbound_format: match inbound {
                MessageFormat::Json => "json".to_string(),
                MessageFormat::Xml => "xml".to_string(),
            },
            payload_json,
            xml_blob_uri: Some(xml_blob_uri),
            xml_sha256: Some(xml_sha256),
        };

        self.clearing.record_message(&record).await?;
        Ok(())
    }
}

async fn put_canonical_xml(
    store: &dyn ObjectStore,
    bucket: &str,
    message_type: &str,
    debtor: &str,
    end_to_end_id: &str,
    canonical_xml: &str,
) -> Result<(String, String), ArchiveError> {
    let key = format!("{message_type}/{debtor}/{end_to_end_id}.xml");
    let path = ObjectPath::from(key.as_str());
    let bytes = canonical_xml.as_bytes();
    let sha256 = sha256_hex(bytes);

    match store
        .put_opts(
            &path,
            PutPayload::from(bytes.to_vec()),
            PutMode::Create.into(),
        )
        .await
    {
        Ok(_) | Err(object_store::Error::AlreadyExists { .. }) => {}
        Err(err) => return Err(err.into()),
    }

    Ok((format!("s3://{bucket}/{key}"), sha256))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use iso20022_codec::decode_pacs008_any;
    use object_store::memory::InMemory;

    const SAMPLE_JSON: &str = r#"{
      "groupHeader": {
        "messageIdentification": "MSG-ARCH-001",
        "creationDateTime": "2026-11-29T12:00:00Z",
        "numberOfTransactions": "1",
        "settlementMethod": "CLRG"
      },
      "creditTransferTransaction": [{
        "paymentIdentification": { "endToEndIdentification": "E2E-ARCH-001" },
        "settlementAmount": { "amount": "125.00", "currency": "USD" },
        "chargeBearer": "SLEV",
        "debtor": { "name": "Alice" },
        "debtorAgent": { "bicfi": "BANKUS33" },
        "creditorAgent": { "bicfi": "BANKGB2L" },
        "creditor": { "name": "Bob" }
      }]
    }"#;

    #[tokio::test]
    async fn archives_canonical_xml_idempotently_and_computes_sha256() {
        let store = InMemory::new();
        let doc = decode_pacs008_any(SAMPLE_JSON, MessageFormat::Json).unwrap();
        let canonical_xml = encode_pacs008(&doc, MessageFormat::Xml).unwrap();

        let (uri1, hash1) = put_canonical_xml(
            &store,
            "clearing-archive",
            "pacs.008",
            "BANKUS33",
            "E2E-ARCH-001",
            &canonical_xml,
        )
        .await
        .unwrap();

        assert_eq!(
            uri1,
            "s3://clearing-archive/pacs.008/BANKUS33/E2E-ARCH-001.xml"
        );
        assert_eq!(hash1.len(), 64);

        // Retry with same key must succeed idempotently.
        let (uri2, hash2) = put_canonical_xml(
            &store,
            "clearing-archive",
            "pacs.008",
            "BANKUS33",
            "E2E-ARCH-001",
            &canonical_xml,
        )
        .await
        .unwrap();
        assert_eq!(uri1, uri2);
        assert_eq!(hash1, hash2);

        let stored = store
            .get(&ObjectPath::from("pacs.008/BANKUS33/E2E-ARCH-001.xml"))
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(stored.as_ref(), canonical_xml.as_bytes());
    }
}
