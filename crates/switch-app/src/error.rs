use iso20022_codec::CodecError;
use switch_domain::{ClearingError, ProxyError, SwitchError};
use switch_postgres::StorageError;
use thiserror::Error;

use crate::{archive::ArchiveError, xmldsig::XmlDsigError};

/// Transport-agnostic application error returned by `switch-app` services.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("unsupported media type: {0}")]
    UnsupportedMediaType(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(&'static str),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    UnprocessableEntity(String),
    #[error("archive unavailable: {0}")]
    ArchiveUnavailable(#[from] ArchiveError),
    #[error("clearing unavailable: {0}")]
    Internal(String),
}

impl From<CodecError> for AppError {
    fn from(err: CodecError) -> Self {
        match err {
            CodecError::UnsupportedMediaType(ct) => Self::UnsupportedMediaType(ct),
            CodecError::XmlSe(inner) => Self::Internal(inner.to_string()),
            CodecError::XmlDe(_)
            | CodecError::XmlRead(_)
            | CodecError::Json(_)
            | CodecError::UnsupportedVersion(_) => Self::BadRequest(err.to_string()),
        }
    }
}

impl From<XmlDsigError> for AppError {
    fn from(err: XmlDsigError) -> Self {
        Self::Unauthorized(err.to_string())
    }
}

impl From<ProxyError> for AppError {
    fn from(err: ProxyError) -> Self {
        Self::BadRequest(err.to_string())
    }
}

impl From<SwitchError> for AppError {
    fn from(err: SwitchError) -> Self {
        match err {
            SwitchError::InvalidParticipant(_) => Self::BadRequest(err.to_string()),
            SwitchError::DuplicateTransaction(_) => Self::Conflict(err.to_string()),
            SwitchError::InsufficientLiquidity
            | SwitchError::Timeout
            | SwitchError::LimitExceeded(_)
            | SwitchError::UnsupportedCurrency(_) => Self::UnprocessableEntity(err.to_string()),
            SwitchError::ParticipantSuspended(_) => Self::Forbidden("participant is suspended"),
        }
    }
}

impl From<ClearingError> for AppError {
    fn from(err: ClearingError) -> Self {
        match err {
            ClearingError::Scheme(inner) => inner.into(),
            ClearingError::InvalidAmount
            | ClearingError::SameParticipant
            | ClearingError::UnknownPosition => Self::BadRequest(err.to_string()),
            ClearingError::UnknownPayment => Self::NotFound(err.to_string()),
            ClearingError::InvalidState(_) | ClearingError::DuplicatePosition => {
                Self::Conflict(err.to_string())
            }
            ClearingError::BalanceOutOfRange => Self::Internal(err.to_string()),
        }
    }
}

impl From<StorageError> for AppError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Clearing(inner) => inner.into(),
            other => Self::Internal(other.to_string()),
        }
    }
}
