mod creditor;
mod error;
mod http;
mod routes;
mod security;

use std::env;
use std::error::Error;

use axum::{
    Extension, Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as ServerBuilder;
use hyper_util::service::TowerToHyperService;
use switch_app::{
    AliasService, DnsService, MessageArchiver, ParticipantService, ParticipantsFileConfig,
    PaymentService, RecallService, XmlDsigVerifier,
};
use switch_postgres::{
    AliasStore, ArchiveStore, ClearingStore, DispatchQueue, DnsStore, ParticipantStore, RecallStore,
};
use tracing_subscriber::EnvFilter;

pub(crate) const DEFAULT_MAX_BODY_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) payments: PaymentService,
    pub(crate) recalls: RecallService,
    pub(crate) aliases: AliasService,
    pub(crate) dns: DnsService,
    pub(crate) participants: ParticipantService,
    pub(crate) admin_api_key: Option<String>,
    pub(crate) settlement_authority_bic: Option<String>,
    pub(crate) max_body_bytes: usize,
    pub(crate) rate_limiter: Option<security::RateLimiter>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    if std::env::var_os("DATABASE_URL").is_none() {
        match dotenvy::dotenv() {
            Ok(_) => {}
            Err(error) if error.not_found() => {}
            Err(_) => return Err("Could not load .env. Check its syntax and permissions.".into()),
        }
    }
    let database_url = env::var("DATABASE_URL")
        .map_err(|_| "Set DATABASE_URL or create a local .env from .env.example")?;
    let pool = switch_postgres::connect(&database_url).await?;
    switch_postgres::migrate(&pool).await?;

    let clearing = ClearingStore::from_pool(pool.clone());
    let aliases = AliasStore::from_pool(pool.clone());
    let dns = DnsStore::from_pool(pool.clone());
    let participant_store = ParticipantStore::from_pool(pool.clone());
    let recall_store = RecallStore::from_pool(pool.clone());
    let queue = DispatchQueue::from_pool(pool.clone());
    let archive_store = ArchiveStore::from_pool(pool);
    let participants = ParticipantService {
        participants: participant_store.clone(),
        clearing: clearing.clone(),
    };

    if let Some(config_path) = resolve_participants_config_path() {
        let cfg = ParticipantsFileConfig::load_from_path(&config_path)?;
        participants.seed_config(&cfg).await?;
        tracing::info!(
            path = %config_path.display(),
            count = cfg.participants.len(),
            "seeded participants configuration"
        );
    }

    let creditor = match env::var("CREDITOR_SIM_PORT") {
        Ok(port) => Some(port.parse()?),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    let xmldsig = if env::var("REQUIRE_XMLDSIG").as_deref() == Ok("true") {
        let keys_raw = env::var("XMLDSIG_PUBLIC_KEYS").unwrap_or_default();
        let verifier = XmlDsigVerifier::from_env_str(&keys_raw)?;
        let stored_participants = participant_store.list(None).await?;
        Some(
            verifier.with_participant_keys(
                stored_participants
                    .iter()
                    .filter_map(|p| p.xmldsig_public_key.as_deref().map(|k| (p.id.as_str(), k))),
            )?,
        )
    } else {
        None
    };
    let archiver = MessageArchiver::from_env(archive_store)?;

    let admin_api_key = env::var("ADMIN_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if admin_api_key.is_none() {
        tracing::warn!(
            "ADMIN_API_KEY is not set; /v1/participants admin endpoints are unauthenticated"
        );
    }

    let settlement_authority_bic = env::var("SETTLEMENT_AUTHORITY_BIC")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let max_body_bytes = match env::var("MAX_BODY_BYTES") {
        Ok(val) => val.parse::<usize>()?,
        Err(env::VarError::NotPresent) => DEFAULT_MAX_BODY_BYTES,
        Err(error) => return Err(error.into()),
    };
    let rate_limiter = match env::var("RATE_LIMIT_RPS") {
        Ok(val) => Some(security::RateLimiter::new(val.parse::<u64>()?)),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };

    let addr = "0.0.0.0:8080";
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let mut worker = tokio::spawn(creditor::run(clearing.clone(), queue));
    let mut recall_worker = tokio::spawn(creditor::run_recalls(recall_store.clone()));
    let router = app(AppState {
        payments: PaymentService {
            clearing: clearing.clone(),
            participants: Some(participants.clone()),
            creditor,
            xmldsig: xmldsig.clone(),
            archiver: archiver.clone(),
        },
        recalls: RecallService {
            recalls: recall_store,
            clearing,
            participants: Some(participants.clone()),
            xmldsig,
            archiver,
        },
        aliases: AliasService { aliases },
        dns: DnsService {
            dns,
            participants: Some(participants.clone()),
        },
        participants,
        admin_api_key,
        settlement_authority_bic,
        max_body_bytes,
        rate_limiter,
    });

    if let (Ok(cert), Ok(key), Ok(ca)) = (
        env::var("TLS_CERT_PATH"),
        env::var("TLS_KEY_PATH"),
        env::var("TLS_CLIENT_CA_PATH"),
    ) {
        let acceptor = security::build_mtls_acceptor(&cert, &key, &ca)?;
        tracing::info!("switch-api listening with mTLS on {addr}");
        loop {
            let (stream, _) = listener.accept().await?;
            let acceptor = acceptor.clone();
            let router = router.clone();
            tokio::spawn(async move {
                let Ok(tls_stream) = acceptor.accept(stream).await else {
                    return;
                };
                let participant_bic = tls_stream
                    .get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|certs| certs.first())
                    .and_then(|der| security::extract_bic_from_der(der.as_ref()));
                let svc = tower::ServiceBuilder::new()
                    .layer(Extension(security::AuthenticatedParticipant(
                        participant_bic,
                    )))
                    .service(router);
                let io = TokioIo::new(tls_stream);
                let _ = ServerBuilder::new(TokioExecutor::new())
                    .serve_connection(io, TowerToHyperService::new(svc))
                    .await;
            });
        }
    } else {
        tracing::info!("switch-api listening on {addr}");
        let result: Result<(), Box<dyn Error>> = tokio::select! {
            serve_result = axum::serve(listener, router) => {
                worker.abort();
                recall_worker.abort();
                serve_result.map_err(Into::into)
            }
            worker_result = &mut worker => {
                recall_worker.abort();
                match worker_result {
                    Ok(()) => Err("creditor dispatch worker exited unexpectedly".into()),
                    Err(err) => Err(format!("creditor dispatch worker panicked: {err}").into()),
                }
            }
            recall_result = &mut recall_worker => {
                worker.abort();
                match recall_result {
                    Ok(()) => Err("recall dispatch worker exited unexpectedly".into()),
                    Err(err) => Err(format!("recall dispatch worker panicked: {err}").into()),
                }
            }
        };
        result?;
    }
    Ok(())
}

/// Builds the Axum router for `switch-api`.
pub(crate) fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "OK" }))
        .route("/v1/pacs008", post(routes::payments::handle_pacs008))
        .route("/v1/pacs004", post(routes::payments::handle_pacs004))
        .route("/v1/pacs009", post(routes::payments::handle_pacs009))
        .route("/v1/pacs028", post(routes::payments::handle_pacs028))
        .route("/v1/camt056", post(routes::recalls::handle_camt056))
        .route("/v1/camt029", post(routes::recalls::handle_camt029))
        .route(
            "/v1/recalls/{case_id}",
            get(routes::recalls::handle_get_recall),
        )
        .route(
            "/v1/payments/{debtor}/{end_to_end_id}",
            get(routes::payments::handle_get_payment),
        )
        .route("/v1/aliases", post(routes::aliases::handle_register_alias))
        .route(
            "/v1/aliases/resolve",
            get(routes::aliases::handle_resolve_alias),
        )
        .route("/v1/dns/pacs008", post(routes::dns::handle_dns_pacs008))
        .route("/v1/dns/batches/close", post(routes::dns::handle_dns_close))
        .route(
            "/v1/dns/batches/{batch_id}/camt053",
            get(routes::dns::handle_dns_statement),
        )
        .merge(admin_routes(state.clone()))
        .layer(DefaultBodyLimit::max(state.max_body_bytes))
        .layer(middleware::from_fn_with_state(
            state.rate_limiter.clone(),
            security::rate_limit_middleware,
        ))
        .with_state(state)
}

fn admin_routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route(
            "/v1/participants",
            get(routes::participants::handle_list_participants)
                .post(routes::participants::handle_register_participant),
        )
        .route(
            "/v1/participants/{id}",
            get(routes::participants::handle_get_participant)
                .patch(routes::participants::handle_update_participant),
        )
        .route(
            "/v1/participants/{id}/positions",
            post(routes::participants::handle_open_position),
        )
        .route(
            "/v1/participants/{id}/positions/credit",
            post(routes::participants::handle_credit_position),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state,
            routes::participants::require_admin_auth,
        ))
}

fn resolve_participants_config_path() -> Option<std::path::PathBuf> {
    if let Ok(path) = env::var("PARTICIPANTS_CONFIG") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    let default_path = std::path::Path::new("participants.toml");
    default_path.exists().then(|| default_path.to_path_buf())
}

#[cfg(test)]
mod tests;
