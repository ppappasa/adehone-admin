use axum::http::header::{HeaderName, HeaderValue};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use synapse_lab_domain::DomainError;
use utoipa::ToSchema;

/// Unified error response payload shared across `/v1/synapse-lab/*` and `/admin/api/*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// Structured API error converted into HTTP responses without leaking internals.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub body: ErrorBody,
    pub retry_after_seconds: Option<u64>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            body: ErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
            retry_after_seconds: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.body.details = Some(details);
        self
    }

    pub fn bad_request(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", message)
    }

    pub fn unauthorized(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, message)
    }

    pub fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }

    pub fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub fn too_many_attempts(retry_after_seconds: u64) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            body: ErrorBody {
                code: "too_many_attempts".into(),
                message: "Too many attempts; please retry later".into(),
                details: Some(json!({ "retryAfterSeconds": retry_after_seconds })),
            },
            retry_after_seconds: Some(retry_after_seconds),
        }
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Resource not found")
    }

    pub fn not_implemented(feature: &str) -> Self {
        Self::new(
            StatusCode::NOT_IMPLEMENTED,
            "not_implemented",
            format!("{feature} is scheduled for a subsequent stage"),
        )
    }

    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            message,
        )
    }

    pub fn internal(context: &str) -> Self {
        tracing::error!(context, "internal server error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "An internal error occurred",
        )
    }
}

impl From<DomainError> for ApiError {
    fn from(err: DomainError) -> Self {
        match err {
            DomainError::InvalidStatusTransition { .. } => {
                Self::conflict("invalid_status_transition", err.to_string())
            }
            DomainError::VersionConflict => Self::conflict(
                "version_conflict",
                "Resource was modified concurrently; reload and retry",
            ),
            DomainError::SelfActionForbidden => {
                Self::forbidden("self_action_forbidden", err.to_string())
            }
            DomainError::PrivilegeEscalationForbidden => {
                Self::forbidden("privilege_escalation_forbidden", err.to_string())
            }
            DomainError::LastSystemAdminProtected => {
                Self::conflict("last_system_admin_protected", err.to_string())
            }
            DomainError::ForbiddenRole => Self::forbidden("forbidden", err.to_string()),
            DomainError::Validation { field, reason } => {
                Self::bad_request("validation_error", format!("Invalid {field}: {reason}"))
                    .with_details(json!({ "field": field }))
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut resp = (self.status, Json(self.body)).into_response();
        if let Some(secs) = self.retry_after_seconds {
            if let Ok(val) = HeaderValue::from_str(&secs.to_string()) {
                resp.headers_mut()
                    .insert(HeaderName::from_static("retry-after"), val);
            }
        }
        resp
    }
}
