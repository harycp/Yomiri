//! Unified HTTP response envelope (`ApiResponse<T>` + `AppError` `IntoResponse` adapter).

pub mod envelope;

pub use envelope::{ApiResponse, PaginationMeta};
