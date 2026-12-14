use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ValidationFieldError {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ErrorResponse {
    pub error: String,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totp_required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

#[derive(Debug, Error)]
pub enum CoreError {
    // 400 Bad Request
    #[error("Bad request: {0}")]
    BadRequest(String),

    // 401 Unauthorized
    #[error("Authentication required: {0}")]
    Unauthorized(String),
    #[error("Invalid credentials")]
    InvalidCredentials,
    #[error("Two-factor authentication code required")]
    TotpRequired,
    #[error("Invalid two-factor authentication code")]
    InvalidTotpCode,
    #[error("Token expired or revoked")]
    TokenInvalid,

    // 403 Forbidden
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("Account is not active (status: {status})")]
    AccountNotActive { status: String },
    #[error("Status transition locked by pending approval gate (request #{request_id})")]
    ApprovalGateLocked { request_id: i64 },
    #[error("Status transition locked by approval gate from status {from_status_id} to {to_status_id}")]
    ApprovalGateMoveLocked {
        request_id: i64,
        gate_id: Option<i64>,
        gate_name: Option<String>,
        from_status_id: i64,
        to_status_id: i64,
    },

    // 404 Not Found
    #[error("{entity} not found")]
    NotFound { entity: &'static str },

    // 409 Conflict
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("Optimistic lock conflict on {entity}")]
    LockConflict { entity: &'static str },

    // 422 Unprocessable Entity
    #[error("Validation failed: {message}")]
    Validation {
        message: String,
        details: Option<Vec<ValidationFieldError>>,
    },
    #[error("Invalid workflow transition from status {from_status_id} to {to_status_id}")]
    InvalidWorkflowTransition {
        from_status_id: i64,
        to_status_id: i64,
    },
    #[error("Approval rejection requires a non-empty reason")]
    ApprovalReasonRequired,
    #[error("No eligible supervisor or approver resolved for step {step_order}")]
    ApproverNotResolved { step_order: i32 },

    // 502 / 500
    #[error("External identity provider error: {0}")]
    ExternalProvider(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

impl CoreError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation {
            message: message.into(),
            details: None,
        }
    }

    pub fn validation_with_details(
        message: impl Into<String>,
        details: Vec<ValidationFieldError>,
    ) -> Self {
        Self::Validation {
            message: message.into(),
            details: Some(details),
        }
    }

    pub fn http_status_code(&self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::Unauthorized(_)
            | Self::InvalidCredentials
            | Self::TotpRequired
            | Self::InvalidTotpCode
            | Self::TokenInvalid => 401,
            Self::Forbidden(_)
            | Self::AccountNotActive { .. }
            | Self::ApprovalGateLocked { .. }
            | Self::ApprovalGateMoveLocked { .. } => 403,
            Self::NotFound { .. } => 404,
            Self::Conflict(_) | Self::LockConflict { .. } => 409,
            Self::Validation { .. }
            | Self::InvalidWorkflowTransition { .. }
            | Self::ApprovalReasonRequired
            | Self::ApproverNotResolved { .. } => 422,
            Self::ExternalProvider(_) => 502,
            Self::Internal(_) => 500,
        }
    }

    pub fn error_code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "BAD_REQUEST",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::InvalidCredentials => "INVALID_CREDENTIALS",
            Self::TotpRequired => "TOTP_REQUIRED",
            Self::InvalidTotpCode => "INVALID_TOTP_CODE",
            Self::TokenInvalid => "TOKEN_INVALID",
            Self::Forbidden(_) => "FORBIDDEN",
            Self::AccountNotActive { .. } => "ACCOUNT_NOT_ACTIVE",
            Self::ApprovalGateLocked { .. } | Self::ApprovalGateMoveLocked { .. } => {
                "APPROVAL_GATE_LOCKED"
            }
            Self::NotFound { .. } => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::LockConflict { .. } => "LOCK_CONFLICT",
            Self::Validation { .. } => "VALIDATION_ERROR",
            Self::InvalidWorkflowTransition { .. } => "INVALID_WORKFLOW_TRANSITION",
            Self::ApprovalReasonRequired => "APPROVAL_REASON_REQUIRED",
            Self::ApproverNotResolved { .. } => "APPROVER_NOT_RESOLVED",
            Self::ExternalProvider(_) => "EXTERNAL_PROVIDER_ERROR",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_error_response(&self) -> ErrorResponse {
        let code = self.error_code().to_string();
        let message = match self {
            Self::Internal(_) => "Internal server error".to_string(),
            other => other.to_string(),
        };
        let totp_required = matches!(self, Self::TotpRequired).then_some(true);
        let details = match self {
            Self::Validation {
                details: Some(d), ..
            } => serde_json::to_value(d).ok(),
            Self::ApprovalGateMoveLocked {
                request_id,
                gate_id,
                gate_name,
                from_status_id,
                to_status_id,
            } => Some(serde_json::json!({
                "request_id": request_id,
                "gate_id": gate_id,
                "gate_name": gate_name,
                "from_status_id": from_status_id,
                "to_status_id": to_status_id,
            })),
            Self::InvalidWorkflowTransition {
                from_status_id,
                to_status_id,
            } => Some(serde_json::json!({
                "from_status_id": from_status_id,
                "to_status_id": to_status_id,
            })),
            _ => None,
        };
        ErrorResponse {
            error: code.clone(),
            code,
            message,
            totp_required,
            details,
        }
    }
}
