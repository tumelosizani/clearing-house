use std::collections::HashMap;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";

#[derive(Debug, Error)]
pub enum XmlDsigError {
    #[error("missing XMLDSig <Signature> element")]
    MissingSignature,
    #[error("malformed XMLDSig element: {0}")]
    MalformedSignature(&'static str),
    #[error("unknown signing key: {0}")]
    UnknownKey(String),
    #[error("XMLDSig digest mismatch")]
    DigestMismatch,
    #[error("XMLDSig signature verification failed")]
    InvalidSignature,
}

/// Configured XMLDSig verifier mapping key IDs (e.g. participant BICs) to Ed25519 public keys.
#[derive(Clone, Debug, Default)]
pub struct XmlDsigVerifier {
    keys: Arc<HashMap<String, VerifyingKey>>,
}

impl XmlDsigVerifier {
    pub fn new(keys: HashMap<String, VerifyingKey>) -> Self {
        Self {
            keys: Arc::new(keys),
        }
    }

    /// Parses `BIC1=<base64_pubkey>,BIC2=<base64_pubkey>` into an [`XmlDsigVerifier`].
    pub fn from_env_str(raw: &str) -> Result<Self, XmlDsigError> {
        let mut keys = HashMap::new();
        for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some((key_id, b64)) = entry.split_once('=') else {
                return Err(XmlDsigError::MalformedSignature(
                    "expected KEY_ID=BASE64_PUBKEY",
                ));
            };
            keys.insert(key_id.trim().to_string(), parse_public_key(b64)?);
        }
        Ok(Self::new(keys))
    }

    /// Merges additional `(key_id, base64_pubkey)` pairs (e.g. from participant configs) into this verifier.
    pub fn with_participant_keys<'a>(
        &self,
        entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, XmlDsigError> {
        let mut merged = (*self.keys).clone();
        for (key_id, b64) in entries {
            merged.insert(key_id.to_string(), parse_public_key(b64)?);
        }
        Ok(Self::new(merged))
    }

    pub fn verify_xml(&self, xml: &str) -> Result<String, XmlDsigError> {
        verify_xml_with_keys(xml, &self.keys)
    }
}

fn parse_public_key(b64: &str) -> Result<VerifyingKey, XmlDsigError> {
    let bytes = BASE64
        .decode(b64.trim())
        .map_err(|_| XmlDsigError::MalformedSignature("invalid base64 public key"))?;
    let array: [u8; 32] = bytes
        .try_into()
        .map_err(|_| XmlDsigError::MalformedSignature("public key must be 32 bytes"))?;
    VerifyingKey::from_bytes(&array)
        .map_err(|_| XmlDsigError::MalformedSignature("invalid Ed25519 public key"))
}

/// Signs an ISO 20022 `<Document>...</Document>` XML payload with an enveloped Ed25519 XMLDSig `<Signature>`.
pub fn sign_xml(xml: &str, signing_key: &SigningKey, key_id: &str) -> Result<String, XmlDsigError> {
    let clean = strip_signature_block(xml)?.unwrap_or_else(|| xml.to_string());
    let close_idx = clean
        .rfind("</Document>")
        .ok_or(XmlDsigError::MalformedSignature("missing </Document>"))?;

    let digest_b64 = BASE64.encode(Sha256::digest(clean.as_bytes()));
    let signed_info = build_signed_info(&digest_b64);
    let sig: Signature = signing_key.sign(signed_info.as_bytes());
    let sig_b64 = BASE64.encode(sig.to_bytes());

    let signature_block = format!(
        "<Signature xmlns=\"{XMLDSIG_NS}\">{signed_info}<SignatureValue>{sig_b64}</SignatureValue><KeyInfo><KeyName>{key_id}</KeyName></KeyInfo></Signature>"
    );

    let mut out = String::with_capacity(clean.len() + signature_block.len());
    out.push_str(&clean[..close_idx]);
    out.push_str(&signature_block);
    out.push_str(&clean[close_idx..]);
    Ok(out)
}

/// Verifies an enveloped XMLDSig `<Signature>` and returns the signed `KeyName` (e.g. participant BIC).
pub fn verify_xml_with_keys(
    xml: &str,
    keys: &HashMap<String, VerifyingKey>,
) -> Result<String, XmlDsigError> {
    let sig_start = xml
        .find("<Signature")
        .ok_or(XmlDsigError::MissingSignature)?;
    let sig_end_rel = xml[sig_start..]
        .find("</Signature>")
        .ok_or(XmlDsigError::MalformedSignature("unclosed <Signature>"))?;
    let sig_end = sig_start + sig_end_rel + "</Signature>".len();
    let sig_block = &xml[sig_start..sig_end];

    let mut unsigned = String::with_capacity(xml.len() - (sig_end - sig_start));
    unsigned.push_str(&xml[..sig_start]);
    unsigned.push_str(&xml[sig_end..]);

    let digest_b64 = extract_tag(sig_block, "DigestValue")?;
    let sig_b64 = extract_tag(sig_block, "SignatureValue")?;
    let key_id = extract_tag(sig_block, "KeyName")?;
    let signed_info = extract_element(sig_block, "SignedInfo")?;

    let expected_digest = BASE64.encode(Sha256::digest(unsigned.as_bytes()));
    if digest_b64 != expected_digest {
        return Err(XmlDsigError::DigestMismatch);
    }

    let vk = keys
        .get(key_id)
        .ok_or_else(|| XmlDsigError::UnknownKey(key_id.to_string()))?;
    let sig_bytes = BASE64
        .decode(sig_b64)
        .map_err(|_| XmlDsigError::MalformedSignature("invalid base64 SignatureValue"))?;
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|_| XmlDsigError::MalformedSignature("invalid Ed25519 signature length"))?;
    vk.verify(signed_info.as_bytes(), &sig)
        .map_err(|_| XmlDsigError::InvalidSignature)?;

    Ok(key_id.to_string())
}

fn build_signed_info(digest_b64: &str) -> String {
    format!(
        "<SignedInfo><CanonicalizationMethod Algorithm=\"http://www.w3.org/2001/10/xml-exc-c14n#\"/><SignatureMethod Algorithm=\"http://www.w3.org/2021/04/xmldsig-more#eddsa-ed25519\"/><Reference URI=\"\"><DigestMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#sha256\"/><DigestValue>{digest_b64}</DigestValue></Reference></SignedInfo>"
    )
}

fn strip_signature_block(xml: &str) -> Result<Option<String>, XmlDsigError> {
    let Some(sig_start) = xml.find("<Signature") else {
        return Ok(None);
    };
    let sig_end_rel = xml[sig_start..]
        .find("</Signature>")
        .ok_or(XmlDsigError::MalformedSignature("unclosed <Signature>"))?;
    let sig_end = sig_start + sig_end_rel + "</Signature>".len();
    let mut out = String::with_capacity(xml.len() - (sig_end - sig_start));
    out.push_str(&xml[..sig_start]);
    out.push_str(&xml[sig_end..]);
    Ok(Some(out))
}

fn extract_tag<'a>(xml: &'a str, tag: &str) -> Result<&'a str, XmlDsigError> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml
        .find(&open)
        .ok_or(XmlDsigError::MalformedSignature("missing XMLDSig tag"))?
        + open.len();
    let end = start
        + xml[start..]
            .find(&close)
            .ok_or(XmlDsigError::MalformedSignature("unclosed XMLDSig tag"))?;
    Ok(xml[start..end].trim())
}

fn extract_element<'a>(xml: &'a str, tag: &str) -> Result<&'a str, XmlDsigError> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = xml
        .find(&open)
        .ok_or(XmlDsigError::MalformedSignature("missing SignedInfo"))?;
    let end = start
        + xml[start..]
            .find(&close)
            .ok_or(XmlDsigError::MalformedSignature("unclosed SignedInfo"))?
        + close.len();
    Ok(&xml[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmldsig_sign_and_verify_roundtrip_and_tamper_detection() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key = signing_key.verifying_key();
        let mut keys = HashMap::new();
        keys.insert("BANKUS33".to_string(), verifying_key);

        let xml = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14"><FIToFICstmrCdtTrf><GrpHdr><MsgId>M1</MsgId></GrpHdr></FIToFICstmrCdtTrf></Document>"#;
        let signed = sign_xml(xml, &signing_key, "BANKUS33").unwrap();
        assert!(signed.contains("<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\">"));

        let signer = verify_xml_with_keys(&signed, &keys).unwrap();
        assert_eq!(signer, "BANKUS33");

        let tampered = signed.replace("<MsgId>M1</MsgId>", "<MsgId>M2</MsgId>");
        assert!(matches!(
            verify_xml_with_keys(&tampered, &keys),
            Err(XmlDsigError::DigestMismatch)
        ));
    }
}
