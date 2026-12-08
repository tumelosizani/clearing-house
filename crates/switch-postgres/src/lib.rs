//! Durable clearing operations backed by PostgreSQL.

mod alias;
mod archive;
mod clearing;
mod dispatch;
mod dns;
mod participant;
mod recall;

use sqlx::{PgPool, postgres::PgPoolOptions};
use switch_domain::ClearingError;
use thiserror::Error;

pub use alias::AliasStore;
pub use archive::{ArchiveStore, MessageArchiveRecord};
pub use clearing::ClearingStore;
pub use dispatch::{DispatchJob, DispatchQueue, DispatchRequest};
pub use dns::{DnsStatementRow, DnsStore};
pub use participant::ParticipantStore;
pub use recall::{
    RecallDispatchJob, RecallDispatchRequest, RecallRecord, RecallStatus, RecallStore,
};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error(transparent)]
    Clearing(#[from] ClearingError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("invalid stored payment state")]
    InvalidPayment,
}

/// Connects to PostgreSQL and returns a connection pool.
pub async fn connect(database_url: &str) -> Result<PgPool, StorageError> {
    let pool = PgPoolOptions::new().connect(database_url).await?;
    Ok(pool)
}

/// Runs workspace database migrations against `pool`.
pub async fn migrate(pool: &PgPool) -> Result<(), StorageError> {
    sqlx::migrate!("../../migrations").run(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
