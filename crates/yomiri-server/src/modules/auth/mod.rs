//! Manual authentication vertical slice (Argon2id + HS256 JWT + Gmail SMTP OTP).

pub mod handler;
pub mod ports;
pub mod repository;
pub mod usecase;
