use std::fs::File;
use std::io::BufReader;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use thiserror::Error;
use tokio_rustls::TlsAcceptor;
use x509_parser::prelude::{FromDer, GeneralName, X509Certificate};

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("TLS configuration error: {0}")]
    TlsConfig(String),
}

/// Optional authenticated participant BIC extracted from a client mTLS certificate.
#[derive(Clone, Debug, Default)]
pub struct AuthenticatedParticipant(pub Option<String>);

/// Builds a `tokio_rustls::TlsAcceptor` requiring client certificates signed by `ca_path`.
pub fn build_mtls_acceptor(
    cert_path: &str,
    key_path: &str,
    ca_path: &str,
) -> Result<TlsAcceptor, SecurityError> {
    let certs = load_certs(cert_path)?;
    let key = load_private_key(key_path)?;
    let ca_certs = load_certs(ca_path)?;

    let mut roots = RootCertStore::empty();
    for ca in ca_certs {
        roots
            .add(ca)
            .map_err(|e| SecurityError::TlsConfig(e.to_string()))?;
    }
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .map_err(|e| SecurityError::TlsConfig(e.to_string()))?;

    let config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
        .map_err(|e| SecurityError::TlsConfig(e.to_string()))?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Extracts the participant BIC from a peer X.509 certificate's SAN DNSName or Subject CN.
pub fn extract_bic_from_der(der: &[u8]) -> Option<String> {
    let (_, cert) = X509Certificate::from_der(der).ok()?;
    if let Ok(Some(san)) = cert.subject_alternative_name() {
        for name in &san.value.general_names {
            if let GeneralName::DNSName(dns) = name {
                return Some((*dns).to_string());
            }
        }
    }
    cert.subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
        .map(str::to_string)
}

fn load_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, SecurityError> {
    let file = File::open(path).map_err(|e| SecurityError::TlsConfig(e.to_string()))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| SecurityError::TlsConfig(e.to_string()))
}

fn load_private_key(path: &str) -> Result<PrivateKeyDer<'static>, SecurityError> {
    let file = File::open(path).map_err(|e| SecurityError::TlsConfig(e.to_string()))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::private_key(&mut reader)
        .map_err(|e| SecurityError::TlsConfig(e.to_string()))?
        .ok_or_else(|| SecurityError::TlsConfig("no private key found in PEM".into()))
}

/// Fixed-window per-second rate limiter for gateway request throttling.
#[derive(Clone, Debug)]
pub struct RateLimiter {
    max_rps: u64,
    window: Arc<Mutex<(u64, u64)>>,
}

impl RateLimiter {
    pub fn new(max_rps: u64) -> Self {
        Self {
            max_rps: max_rps.max(1),
            window: Arc::new(Mutex::new((0, 0))),
        }
    }

    pub fn allow(&self) -> bool {
        let now_sec = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut guard = self.window.lock().unwrap_or_else(|e| e.into_inner());
        if guard.0 != now_sec {
            *guard = (now_sec, 1);
            return true;
        }
        if guard.1 >= self.max_rps {
            return false;
        }
        guard.1 += 1;
        true
    }
}

pub(crate) async fn rate_limit_middleware(
    State(limiter): State<Option<RateLimiter>>,
    req: Request,
    next: Next,
) -> Response {
    if req.uri().path() != "/health"
        && let Some(limiter) = limiter.as_ref()
        && !limiter.allow()
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::CONTENT_TYPE, "application/problem+json")],
            Json(serde_json::json!({
                "status": 429,
                "code": "rate_limited",
                "detail": "Rate limit exceeded"
            })),
        )
            .into_response();
    }
    next.run(req).await
}
