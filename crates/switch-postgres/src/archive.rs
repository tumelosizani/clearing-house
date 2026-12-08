use sqlx::PgPool;

use crate::StorageError;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct MessageArchiveRecord {
    pub debtor: String,
    pub end_to_end_id: String,
    pub message_id: String,
    pub message_type: String,
    pub inbound_format: String,
    pub payload_json: Option<serde_json::Value>,
    pub xml_blob_uri: Option<String>,
    pub xml_sha256: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ArchiveStore {
    pool: PgPool,
}

impl ArchiveStore {
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Persists message archive metadata idempotently for `(debtor, end_to_end_id, message_type)`.
    pub async fn record_message(&self, record: &MessageArchiveRecord) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO clearing_messages
             (debtor, end_to_end_id, message_id, message_type, inbound_format, payload_json, xml_blob_uri, xml_sha256)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (debtor, end_to_end_id, message_type) DO NOTHING",
        )
        .bind(&record.debtor)
        .bind(&record.end_to_end_id)
        .bind(&record.message_id)
        .bind(&record.message_type)
        .bind(&record.inbound_format)
        .bind(&record.payload_json)
        .bind(&record.xml_blob_uri)
        .bind(&record.xml_sha256)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetches archived message metadata by `(debtor, end_to_end_id, message_type)`.
    pub async fn get_message(
        &self,
        debtor: &str,
        end_to_end_id: &str,
        message_type: &str,
    ) -> Result<Option<MessageArchiveRecord>, StorageError> {
        let row = sqlx::query_as::<_, MessageArchiveRecord>(
            "SELECT debtor, end_to_end_id, message_id, message_type, inbound_format, payload_json, xml_blob_uri, xml_sha256
             FROM clearing_messages
             WHERE debtor = $1 AND end_to_end_id = $2 AND message_type = $3",
        )
        .bind(debtor)
        .bind(end_to_end_id)
        .bind(message_type)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }
}
