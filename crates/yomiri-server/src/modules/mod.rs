//! Vertical feature slices organized by Clean Architecture boundaries:
//! `handler/` (HTTP transport) -> `usecase/` (pure orchestration) -> `ports.rs` <- `repository/` (DB adapters).

pub mod auth;
pub mod books;
pub mod mail;
pub mod media;
pub mod storage;
pub mod sync;
pub mod system;
