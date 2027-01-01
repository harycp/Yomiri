//! Local App Lock PIN/Password hashing and constant-time verification using Argon2id.
//!
//! Security guarantees:
//! - Random 16-byte OS CSPRNG salt per secret (Argon2id via `argon2` crate).
//! - Constant-time verification (`PasswordHash` + `Argon2::verify_password`).
//! - Never stores plaintext secrets; callers persist the PHC hash exclusively inside
//!   the OS Keyring (`"yomiri.vault"`).

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use yomiri_models::{AppLockMode, YomiriError, YomiriResult};

/// Validates PIN/Password strength rules and hashes it with Argon2id.
pub fn hash_app_lock_secret(mode: AppLockMode, raw_secret: &str) -> YomiriResult<String> {
    let secret = raw_secret.trim();
    match mode {
        AppLockMode::Pin => {
            if secret.len() < 4 || secret.len() > 8 || !secret.bytes().all(|b| b.is_ascii_digit()) {
                return Err(YomiriError::ValidationError(
                    "PIN harus terdiri dari 4 hingga 8 angka.".to_string(),
                ));
            }
        }
        AppLockMode::Password => {
            if secret.len() < 4 || secret.len() > 128 {
                return Err(YomiriError::ValidationError(
                    "Kata sandi minimal 4 karakter.".to_string(),
                ));
            }
        }
    }

    let mut salt_bytes = [0u8; 16];
    getrandom::getrandom(&mut salt_bytes)
        .map_err(|_| YomiriError::ServiceError("Gagal membuat salt acak.".to_string()))?;
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|_| YomiriError::ServiceError("Gagal menyandikan salt.".to_string()))?;
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(secret.as_bytes(), &salt)
        .map_err(|_| YomiriError::ServiceError("Gagal mengamankan kode kunci.".to_string()))?
        .to_string();
    Ok(hash)
}

/// Reject missing or damaged PHC fields before reporting a usable lock.
pub fn valid_lock_hash(value: &str) -> bool {
    PasswordHash::new(value).is_ok_and(|hash| {
        hash.algorithm.as_str() == "argon2id"
            && hash.salt.is_some()
            && hash.hash.is_some()
            && argon2::Params::try_from(&hash).is_ok()
    })
}

/// Verifies a user-supplied PIN/Password against a stored Argon2id PHC hash in constant time.
#[must_use]
pub fn verify_app_lock_secret(raw_secret: &str, stored_hash: &str) -> bool {
    let secret = raw_secret.trim();
    if secret.is_empty() || stored_hash.is_empty() {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(secret.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_pin_and_password_safely() {
        assert!(hash_app_lock_secret(AppLockMode::Pin, "12a4").is_err());
        assert!(hash_app_lock_secret(AppLockMode::Pin, "123").is_err());

        let pin_hash = hash_app_lock_secret(AppLockMode::Pin, "2580").unwrap();
        assert!(pin_hash.starts_with("$argon2id$"));
        assert!(verify_app_lock_secret("2580", &pin_hash));
        assert!(!verify_app_lock_secret("2581", &pin_hash));

        let pw_hash = hash_app_lock_secret(AppLockMode::Password, "rahasia-baca").unwrap();
        assert!(verify_app_lock_secret("rahasia-baca", &pw_hash));
        assert!(!verify_app_lock_secret("salah", &pw_hash));
    }
}
