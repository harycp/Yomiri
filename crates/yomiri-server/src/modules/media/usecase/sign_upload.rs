//! Pure usecase generating deterministic Cloudinary signed direct upload parameters.

use chrono::Utc;
use uuid::Uuid;

use crate::{
    domain::media::{SignCoverUploadInput, UploadSignatureResponse},
    pkg::{error::AppResult, storage::CoverStoragePort},
};

pub fn sign_cover_upload<S: CoverStoragePort>(
    storage: &S,
    user_id: Uuid,
    input: SignCoverUploadInput,
) -> AppResult<UploadSignatureResponse> {
    storage.sign_direct_upload(&user_id.to_string(), &input.book_id.to_string(), Utc::now())
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    #[derive(Clone)]
    struct MockCoverStorage;

    impl CoverStoragePort for MockCoverStorage {
        fn sign_direct_upload(
            &self,
            user_id: &str,
            book_id: &str,
            now: DateTime<Utc>,
        ) -> AppResult<UploadSignatureResponse> {
            Ok(UploadSignatureResponse {
                cloud_name: "mock-cloud".to_string(),
                api_key: "mock-key".to_string(),
                timestamp: now.timestamp(),
                folder: format!("yomiri/covers/{user_id}"),
                public_id: format!("cover_{book_id}"),
                signature: "a".repeat(64),
                upload_url: "https://api.cloudinary.com/v1_1/mock-cloud/image/upload".to_string(),
                allowed_formats: "jpg,jpeg,png,webp".to_string(),
                max_bytes: 5_242_880,
            })
        }

        fn verify_callback_signature(
            &self,
            _public_id: &str,
            _version: &str,
            _provided_signature: &str,
        ) -> AppResult<bool> {
            Ok(true)
        }
    }

    #[test]
    fn signs_upload_scoped_to_authenticated_user_and_book() {
        let uid = Uuid::now_v7();
        let bid = Uuid::now_v7();
        let res = sign_cover_upload(
            &MockCoverStorage,
            uid,
            SignCoverUploadInput { book_id: bid },
        )
        .expect("sign");

        assert_eq!(res.folder, format!("yomiri/covers/{uid}"));
        assert_eq!(res.public_id, format!("cover_{bid}"));
        assert_eq!(res.signature.len(), 64);
    }
}
