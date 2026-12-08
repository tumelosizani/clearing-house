mod chaos;
mod creditor;
mod debtor;

use std::sync::{Arc, atomic::AtomicU64};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use iso20022_codec::MessageFormat;
use tracing_subscriber::EnvFilter;

use creditor::{Creditor, Outcome};
use debtor::{DebtorConfig, run_debtor_load};

#[derive(Debug, Parser)]
#[command(
    name = "participant-sim",
    about = "Multi-bank ISO 20022 load generator and chaos simulator"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a simulated creditor bank endpoint receiving forwarded pacs.008 instructions.
    Creditor {
        #[arg(long, default_value = "BANKGB2L")]
        bic: String,
        #[arg(long, default_value_t = 8081)]
        port: u16,
        #[arg(long, value_enum, default_value = "accept")]
        outcome: Outcome,
        /// Probability (0.0..=1.0) of overriding outcome with RJCT.
        #[arg(long, default_value_t = 0.0)]
        chaos_reject_rate: f64,
        /// Probability (0.0..=1.0) of overriding outcome with an indefinite hang (timeout).
        #[arg(long, default_value_t = 0.0)]
        chaos_timeout_rate: f64,
        /// Artificial response delay in milliseconds.
        #[arg(long, default_value_t = 0)]
        chaos_latency_ms: u64,
    },
    /// Run a debtor bank load generator and chaos injector against switch-api.
    Debtor {
        #[arg(long, default_value = "http://127.0.0.1:8080")]
        gateway_url: String,
        #[arg(long, default_value = "BANKUS33")]
        debtor_bic: String,
        #[arg(long, default_value = "BANKGB2L")]
        creditor_bic: String,
        #[arg(long, default_value = "USD")]
        currency: String,
        #[arg(long, default_value_t = 100)]
        tps: u64,
        #[arg(long, default_value = "10s")]
        duration: String,
        #[arg(long, default_value_t = 16)]
        concurrency: usize,
        #[arg(long, value_enum, default_value = "xml")]
        format: WireFormat,
        /// Probability (0.0..=1.0) of injecting a chaos fault (duplicate E2E, invalid BIC, AM04, malformed body).
        #[arg(long, default_value_t = 0.0)]
        chaos_rate: f64,
        /// Deterministic PRNG seed for reproducible chaos runs.
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum WireFormat {
    Xml,
    Json,
}

impl From<WireFormat> for MessageFormat {
    fn from(value: WireFormat) -> Self {
        match value {
            WireFormat::Xml => MessageFormat::Xml,
            WireFormat::Json => MessageFormat::Json,
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let args = Args::parse();
    match args.command {
        Command::Creditor {
            bic,
            port,
            outcome,
            chaos_reject_rate,
            chaos_timeout_rate,
            chaos_latency_ms,
        } => {
            creditor::serve(
                port,
                Creditor {
                    bic,
                    outcome,
                    chaos_reject_rate,
                    chaos_timeout_rate,
                    chaos_latency_ms,
                    rng_state: Arc::new(AtomicU64::new(1337)),
                },
            )
            .await?;
        }
        Command::Debtor {
            gateway_url,
            debtor_bic,
            creditor_bic,
            currency,
            tps,
            duration,
            concurrency,
            format,
            chaos_rate,
            seed,
        } => {
            let dur = parse_duration(&duration)?;
            run_debtor_load(DebtorConfig {
                gateway_url,
                debtor_bic,
                creditor_bic,
                currency,
                tps: tps.max(1),
                duration: dur,
                concurrency: concurrency.max(1),
                format: format.into(),
                chaos_rate: chaos_rate.clamp(0.0, 1.0),
                seed,
            })
            .await?;
        }
    }
    Ok(())
}

fn parse_duration(raw: &str) -> Result<Duration, Box<dyn std::error::Error>> {
    let trimmed = raw.trim();
    if let Some(ms) = trimmed.strip_suffix("ms") {
        return Ok(Duration::from_millis(ms.parse()?));
    }
    if let Some(s) = trimmed.strip_suffix('s') {
        return Ok(Duration::from_secs(s.parse()?));
    }
    if let Some(m) = trimmed.strip_suffix('m') {
        return Ok(Duration::from_secs(m.parse::<u64>()? * 60));
    }
    Ok(Duration::from_secs(trimmed.parse()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_duration_units() {
        assert_eq!(parse_duration("500ms").unwrap(), Duration::from_millis(500));
        assert_eq!(parse_duration("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_duration("2m").unwrap(), Duration::from_secs(120));
        assert_eq!(parse_duration("15").unwrap(), Duration::from_secs(15));
    }
}
