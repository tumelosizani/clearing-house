//! Application layer orchestrating ISO 20022 validation, archiving, XMLDSig, and PostgreSQL stores.

pub mod archive;
pub mod config;
pub mod error;
pub mod services;
pub mod xmldsig;

pub use archive::{ArchiveError, MessageArchiver};
pub use config::{OpeningBalanceConfig, ParticipantsFileConfig};
pub use error::AppError;
pub use services::{
    AliasService, DnsService, ParticipantService, PaymentService, PaymentView, RecallService,
    StatusOutcome,
};
pub use xmldsig::{XmlDsigError, XmlDsigVerifier, sign_xml};
