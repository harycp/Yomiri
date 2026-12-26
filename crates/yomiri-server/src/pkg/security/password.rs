//! Argon2id password hashing and verification primitives.

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};

use crate::pkg::error::{AppError, AppResult, ErrorReason};

pub fn validate_password(plain: &str) -> AppResult<()> {
    if plain.len() < 8 {
        return Err(AppError::bad_request(
            ErrorReason::WeakPassword,
            "Password minimal 8 karakter",
        ));
    }
    Ok(())
}

pub fn hash_password(plain: &str) -> AppResult<String> {
    validate_password(plain)?;
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| AppError::internal(format!("Argon2 hash failed: {err}")))
}

pub fn verify_password(plain: &str, encoded_hash: &str) -> AppResult<bool> {
    let parsed = PasswordHash::new(encoded_hash)
        .map_err(|err| AppError::internal(format!("Corrupt password hash: {err}")))?;
    Ok(Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_password_with_argon2id() {
        let hashed = hash_password("yomiri_strong_pass_123").expect("hash");
        assert!(verify_password("yomiri_strong_pass_123", &hashed).expect("verify"));
        assert!(!verify_password("wrong_password", &hashed).expect("verify wrong"));
    }

    #[test]
    fn rejects_short_passwords() {
        let err = hash_password("short").expect_err("must reject short password");
        assert_eq!(err.reason, ErrorReason::WeakPassword);
    }
}
