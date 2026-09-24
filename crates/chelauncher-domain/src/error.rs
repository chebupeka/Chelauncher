use thiserror::Error;

pub type Result<T> = std::result::Result<T, DomainError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidInput,
    NotFound,
    Conflict,
    IntegrityFailure,
    Incompatible,
    AuthenticationRequired,
    ManualActionRequired,
    ExternalServiceUnavailable,
    Io,
    Internal,
}

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("invalid {field}: {reason}")]
    InvalidInput { field: &'static str, reason: String },

    #[error("{entity} was not found: {id}")]
    NotFound { entity: &'static str, id: String },

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("integrity verification failed for {artifact}: {reason}")]
    IntegrityFailure { artifact: String, reason: String },

    #[error("incompatible selection: {0}")]
    Incompatible(String),

    #[error("authentication is required for {0}")]
    AuthenticationRequired(&'static str),

    #[error("manual action is required: {0}")]
    ManualActionRequired(String),

    #[error("external service is unavailable: {0}")]
    ExternalServiceUnavailable(String),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("internal error: {0}")]
    Internal(String),
}

impl DomainError {
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidInput { .. } => ErrorCode::InvalidInput,
            Self::NotFound { .. } => ErrorCode::NotFound,
            Self::Conflict(_) => ErrorCode::Conflict,
            Self::IntegrityFailure { .. } => ErrorCode::IntegrityFailure,
            Self::Incompatible(_) => ErrorCode::Incompatible,
            Self::AuthenticationRequired(_) => ErrorCode::AuthenticationRequired,
            Self::ManualActionRequired(_) => ErrorCode::ManualActionRequired,
            Self::ExternalServiceUnavailable(_) => ErrorCode::ExternalServiceUnavailable,
            Self::Io(_) => ErrorCode::Io,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }

    pub const fn user_message_key(&self) -> &'static str {
        match self.code() {
            ErrorCode::InvalidInput => "error.invalid_input",
            ErrorCode::NotFound => "error.not_found",
            ErrorCode::Conflict => "error.conflict",
            ErrorCode::IntegrityFailure => "error.integrity_failure",
            ErrorCode::Incompatible => "error.incompatible",
            ErrorCode::AuthenticationRequired => "error.authentication_required",
            ErrorCode::ManualActionRequired => "error.manual_action_required",
            ErrorCode::ExternalServiceUnavailable => "error.service_unavailable",
            ErrorCode::Io => "error.io",
            ErrorCode::Internal => "error.internal",
        }
    }
}
