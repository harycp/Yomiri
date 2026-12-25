//! Unified JSON response envelope enforced across Desktop, Android, and Web clients.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::pkg::{
    error::{AppError, FieldViolation, ResponseCode, SuccessReason},
    middleware::correlation_id::current_correlation_id,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginationMeta {
    pub page: u32,
    pub per_page: u32,
    pub total_items: u64,
    pub total_pages: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse<T: Serialize> {
    pub success: bool,
    pub code: u16,
    pub status: serde_json::Value,
    pub message: String,
    pub correlation_id: String,
    pub data: Option<T>,
    pub meta: Option<PaginationMeta>,
    pub errors: Option<Vec<FieldViolation>>,
}

impl<T: Serialize> ApiResponse<T> {
    fn success_envelope(
        code: ResponseCode,
        reason: SuccessReason,
        data: T,
        meta: Option<PaginationMeta>,
        message: impl Into<String>,
        correlation_id: impl Into<String>,
    ) -> Self {
        Self {
            success: true,
            code: code.as_u16(),
            status: serde_json::Value::String(reason.as_str().to_string()),
            message: message.into(),
            correlation_id: correlation_id.into(),
            data: Some(data),
            meta,
            errors: None,
        }
    }

    #[must_use]
    pub fn ok(data: T, message: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self::success_envelope(
            ResponseCode::Ok,
            SuccessReason::Ok,
            data,
            None,
            message,
            correlation_id,
        )
    }

    #[must_use]
    pub fn ok_paginated(
        data: T,
        meta: PaginationMeta,
        message: impl Into<String>,
        correlation_id: impl Into<String>,
    ) -> Self {
        Self::success_envelope(
            ResponseCode::Ok,
            SuccessReason::Ok,
            data,
            Some(meta),
            message,
            correlation_id,
        )
    }

    #[must_use]
    pub fn created(data: T, message: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self::success_envelope(
            ResponseCode::Created,
            SuccessReason::Created,
            data,
            None,
            message,
            correlation_id,
        )
    }
}

impl<T: Serialize> IntoResponse for ApiResponse<T> {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.code).unwrap_or(StatusCode::OK);
        (status, Json(self)).into_response()
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let correlation_id = current_correlation_id();
        if let Some(source) = self.internal_source() {
            tracing::error!(
                correlation_id = %correlation_id,
                reason = %self.reason.as_str(),
                internal_source = %source,
                "Request failed with internal error source"
            );
        }

        let status =
            StatusCode::from_u16(self.code.as_u16()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

        let body = ApiResponse::<()> {
            success: false,
            code: self.code.as_u16(),
            status: serde_json::Value::String(self.reason.as_str().to_string()),
            message: self.message,
            correlation_id,
            data: None,
            meta: None,
            errors: self.details,
        };

        (status, Json(body)).into_response()
    }
}
