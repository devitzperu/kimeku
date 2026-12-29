//! Errores HTTP uniformes: `{"error": {"code": "...", "message": "..."}}`.
//! Los errores internos se registran en el log y NUNCA se envían al cliente.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("no autenticado")]
    Unauthorized,
    #[error("acceso denegado")]
    Forbidden,
    /// Petición con cookie de sesión que modifica datos sin `X-CSRF-Token` válido
    /// (403, código `csrf_invalid`, distinto de una falta de permisos).
    #[error("token CSRF ausente o no válido: recarga la página e inténtalo de nuevo")]
    CsrfInvalid,
    #[error("no encontrado")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("archivo demasiado grande")]
    PayloadTooLarge,
    #[error("tipo de archivo no permitido")]
    UnsupportedMediaType,
    #[error("demasiadas solicitudes")]
    TooManyRequests,
    /// Servidor saturado (p. ej. cálculos de contraseñas); responde 503 con `Retry-After`.
    #[error("servicio temporalmente no disponible, reintenta en unos segundos")]
    ServiceUnavailable { retry_after_secs: u64 },
    #[error("error interno")]
    Internal(#[from] anyhow::Error),
}

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    pub code: &'static str,
    pub message: String,
}

impl AppError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self::BadRequest(msg.into())
    }
    fn status_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            Self::CsrfInvalid => (StatusCode::FORBIDDEN, "csrf_invalid"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            Self::PayloadTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            Self::UnsupportedMediaType => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type")
            }
            Self::TooManyRequests => (StatusCode::TOO_MANY_REQUESTS, "too_many_requests"),
            Self::ServiceUnavailable { .. } => {
                (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")
            }
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_code();
        if let Self::Internal(e) = &self {
            tracing::error!(error = ?e, "error interno");
        }
        let mut resp = (
            status,
            Json(ErrorBody {
                error: ErrorDetail {
                    code,
                    message: self.to_string(),
                },
            }),
        )
            .into_response();
        if let Self::ServiceUnavailable { retry_after_secs } = self {
            resp.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from(retry_after_secs.max(1)),
            );
        }
        resp
    }
}

impl From<kimeku_core::password::PasswordError> for AppError {
    fn from(e: kimeku_core::password::PasswordError) -> Self {
        match e {
            kimeku_core::password::PasswordError::Busy => {
                tracing::warn!("cálculos de contraseña saturados: 503");
                Self::ServiceUnavailable {
                    retry_after_secs: 2,
                }
            }
            other => Self::Internal(other.into()),
        }
    }
}

impl From<kimeku_authz::Forbidden> for AppError {
    fn from(_: kimeku_authz::Forbidden) -> Self {
        Self::Forbidden
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::RowNotFound => Self::NotFound,
            sqlx::Error::Database(db) => match db.code().as_deref() {
                Some("23505") => Self::Conflict("ya existe un registro con esos datos".into()),
                Some("23503") => {
                    Self::Conflict("el registro está relacionado con otros datos".into())
                }
                Some("23514") => Self::BadRequest("datos no válidos".into()),
                _ => Self::Internal(e.into()),
            },
            _ => Self::Internal(e.into()),
        }
    }
}
