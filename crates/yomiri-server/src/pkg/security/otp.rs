//! Cryptographically random 6-digit OTP generator and SHA-256 token hashing helpers.

use rand::Rng;
use sha2::{Digest, Sha256};

#[must_use]
pub fn generate_numeric_otp() -> String {
    let mut rng = rand::thread_rng();
    format!("{:06}", rng.gen_range(0..1_000_000))
}

#[must_use]
pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_six_digit_otp_and_hashes_deterministically() {
        let otp = generate_numeric_otp();
        assert_eq!(otp.len(), 6);
        assert!(otp.chars().all(|c| c.is_ascii_digit()));

        let h1 = sha256_hex(&otp);
        let h2 = sha256_hex(&otp);
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
    }
}
