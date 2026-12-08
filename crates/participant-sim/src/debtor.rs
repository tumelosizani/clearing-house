use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use axum::{
    body::{Body, to_bytes},
    http::{Request, header},
};
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use iso20022_codec::{MessageFormat, Pacs002Json, TransactionStatus, decode};
use tokio::task::JoinSet;

use crate::chaos::{XorShift64, build_payload, select_chaos_fault};

pub(crate) struct DebtorConfig {
    pub(crate) gateway_url: String,
    pub(crate) debtor_bic: String,
    pub(crate) creditor_bic: String,
    pub(crate) currency: String,
    pub(crate) tps: u64,
    pub(crate) duration: Duration,
    pub(crate) concurrency: usize,
    pub(crate) format: MessageFormat,
    pub(crate) chaos_rate: f64,
    pub(crate) seed: u64,
}

#[derive(Default)]
struct LoadStats {
    sent: AtomicU64,
    accp: AtomicU64,
    acsc: AtomicU64,
    rjct: AtomicU64,
    http_4xx: AtomicU64,
    http_5xx: AtomicU64,
    transport_err: AtomicU64,
}

pub(crate) async fn run_debtor_load(cfg: DebtorConfig) -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::builder(TokioExecutor::new()).build_http();
    let stats = Arc::new(LoadStats::default());
    let mut latencies_us = Vec::new();
    let mut rng = XorShift64::new(cfg.seed);
    let mut in_flight: JoinSet<Result<u64, ()>> = JoinSet::new();

    let period = Duration::from_secs_f64(1.0 / cfg.tps as f64);
    let mut ticker = tokio::time::interval(period);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let endpoint = format!("{}/v1/pacs008", cfg.gateway_url.trim_end_matches('/'));
    let start = Instant::now();
    let deadline = start + cfg.duration;
    let mut seq: u64 = 0;

    tracing::info!(
        %endpoint,
        tps = cfg.tps,
        duration_secs = cfg.duration.as_secs_f64(),
        chaos_rate = cfg.chaos_rate,
        "starting debtor load generator"
    );

    while Instant::now() < deadline {
        ticker.tick().await;
        while let Some(res) = in_flight.try_join_next() {
            if let Ok(Ok(us)) = res {
                latencies_us.push(us);
            }
        }
        if in_flight.len() >= cfg.concurrency {
            if let Some(res) = in_flight.join_next().await
                && let Ok(Ok(us)) = res
            {
                latencies_us.push(us);
            }
            continue;
        }

        seq += 1;
        let fault = select_chaos_fault(&mut rng, cfg.chaos_rate, seq);
        let payload = build_payload(&cfg, seq, fault)?;
        let client = client.clone();
        let stats = stats.clone();
        let url = endpoint.clone();
        let content_type = cfg.format.content_type();
        let format = cfg.format;

        in_flight.spawn(async move {
            stats.sent.fetch_add(1, Ordering::Relaxed);
            let req_start = Instant::now();
            let request = Request::post(&url)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::ACCEPT, content_type)
                .body(Body::from(payload))
                .map_err(|_| ())?;
            let response = match client.request(request).await {
                Ok(resp) => resp,
                Err(_) => {
                    stats.transport_err.fetch_add(1, Ordering::Relaxed);
                    return Err(());
                }
            };
            let status = response.status();
            let bytes = to_bytes(Body::new(response.into_body()), 64 * 1024)
                .await
                .map_err(|_| ())?;
            let elapsed_us = req_start.elapsed().as_micros() as u64;

            if status.is_success() {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    record_pacs002_status(&stats, text, format);
                }
            } else if status.is_client_error() {
                stats.http_4xx.fetch_add(1, Ordering::Relaxed);
            } else {
                stats.http_5xx.fetch_add(1, Ordering::Relaxed);
            }
            Ok(elapsed_us)
        });
    }

    while let Some(res) = in_flight.join_next().await {
        if let Ok(Ok(us)) = res {
            latencies_us.push(us);
        }
    }

    let elapsed = start.elapsed().as_secs_f64().max(0.001);
    let sent = stats.sent.load(Ordering::Relaxed);
    latencies_us.sort_unstable();
    let p50 = percentile(&latencies_us, 50);
    let p95 = percentile(&latencies_us, 95);
    let p99 = percentile(&latencies_us, 99);

    println!(
        "Load run complete in {elapsed:.2}s | sent={sent} ({:.1} req/s) | ACCP={} ACSC={} RJCT={} | 4xx={} 5xx={} err={} | p50={p50}us p95={p95}us p99={p99}us",
        sent as f64 / elapsed,
        stats.accp.load(Ordering::Relaxed),
        stats.acsc.load(Ordering::Relaxed),
        stats.rjct.load(Ordering::Relaxed),
        stats.http_4xx.load(Ordering::Relaxed),
        stats.http_5xx.load(Ordering::Relaxed),
        stats.transport_err.load(Ordering::Relaxed),
    );
    Ok(())
}

fn record_pacs002_status(stats: &LoadStats, body: &str, format: MessageFormat) {
    let status = match format {
        MessageFormat::Json => decode::<Pacs002Json>(body, MessageFormat::Json)
            .ok()
            .map(|j| j.transaction_information.transaction_status),
        MessageFormat::Xml => {
            if body.contains("<status>ACCP</status>") {
                Some(TransactionStatus::AcceptedCustomerProfile)
            } else if body.contains("<status>ACSC</status>") {
                Some(TransactionStatus::AcceptedSettlementCompleted)
            } else if body.contains("<status>RJCT</status>") {
                Some(TransactionStatus::Rejected)
            } else {
                None
            }
        }
    };
    match status {
        Some(TransactionStatus::AcceptedCustomerProfile) => {
            stats.accp.fetch_add(1, Ordering::Relaxed);
        }
        Some(TransactionStatus::AcceptedSettlementCompleted) => {
            stats.acsc.fetch_add(1, Ordering::Relaxed);
        }
        Some(TransactionStatus::Rejected) => {
            stats.rjct.fetch_add(1, Ordering::Relaxed);
        }
        None => {}
    }
}

fn percentile(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) * pct) / 100;
    sorted[idx]
}
