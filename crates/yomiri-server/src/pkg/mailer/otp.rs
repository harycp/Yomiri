//! Yomiri account email content and MIME layout shared by all verification flows.

use lettre::message::{Attachment, MultiPart, SinglePart, header::ContentType};

use crate::{
    domain::auth::OtpPurpose,
    pkg::{
        constants::OTP_TTL_SECS,
        error::{AppError, AppResult},
    },
};

const LOGO: &[u8] = include_bytes!("yomiri-mark.png");
const TEMPLATE: &str = include_str!("otp.html");
const WARNING: &str = "Jangan bagikan kode ini kepada siapa pun.";
const IGNORE: &str = "Jika Anda tidak meminta kode ini, abaikan email ini.";

pub(super) struct OtpEmail {
    pub subject: &'static str,
    plain: String,
    html: String,
    logo_id: String,
}

impl OtpEmail {
    pub fn render(purpose: OtpPurpose, code: &str) -> AppResult<Self> {
        // Keep the six digits contiguous for copy/paste and OTP autofill.
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::internal("Format kode verifikasi tidak valid"));
        }
        let (subject, heading, instructions) = match purpose {
            OtpPurpose::VerifyEmail => (
                "Verifikasi email Anda di Yomiri",
                "Verifikasi email Anda",
                "Masukkan kode berikut di Yomiri untuk mengonfirmasi alamat email Anda.",
            ),
            OtpPurpose::LoginOtp => (
                "Kode masuk Yomiri",
                "Selamat datang kembali",
                "Masukkan kode berikut di Yomiri untuk masuk dan melanjutkan bacaan Anda.",
            ),
            OtpPurpose::ResetPassword => (
                "Atur ulang kata sandi Yomiri",
                "Atur ulang kata sandi",
                "Masukkan kode berikut di Yomiri untuk membuat kata sandi baru.",
            ),
        };
        let minutes = OTP_TTL_SECS / 60;
        let logo_id = format!("mark-{}@yomiri", uuid::Uuid::now_v7());
        let plain = format!(
            "Yomiri\n\n{heading}\n\n{instructions}\n\n{code}\n\nKode berlaku selama {minutes} menit.\n\n{WARNING} {IGNORE}"
        );
        // Only fixed editorial copy, generated IDs and validated digits enter the HTML.
        let html = TEMPLATE
            .replace("{{heading}}", heading)
            .replace("{{instructions}}", instructions)
            .replace("{{code}}", code)
            .replace("{{minutes}}", &minutes.to_string())
            .replace("{{warning}}", WARNING)
            .replace("{{ignore}}", IGNORE)
            .replace("{{logo_id}}", &logo_id);
        Ok(Self {
            subject,
            plain,
            html,
            logo_id,
        })
    }

    pub fn into_body(self) -> MultiPart {
        let logo = Attachment::new_inline(self.logo_id).body(
            LOGO.to_vec(),
            ContentType::parse("image/png").expect("valid image MIME"),
        );
        let rich = MultiPart::related()
            .singlepart(SinglePart::html(self.html))
            .singlepart(logo);
        MultiPart::alternative()
            .singlepart(SinglePart::plain(self.plain))
            .multipart(rich)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_purpose_has_reader_friendly_copy_and_a_code_free_subject() {
        for (purpose, phrase) in [
            (OtpPurpose::VerifyEmail, "mengonfirmasi alamat email"),
            (OtpPurpose::LoginOtp, "melanjutkan bacaan"),
            (OtpPurpose::ResetPassword, "kata sandi baru"),
        ] {
            let mail = OtpEmail::render(purpose, "012345").unwrap();
            assert!(!mail.subject.contains("012345"));
            for body in [&mail.plain, &mail.html] {
                assert!(body.contains(phrase));
                assert!(!body.contains(purpose.as_str()));
                assert_eq!(body.matches("012345").count(), 1);
                assert!(body.contains(&format!("{} menit", OTP_TTL_SECS / 60)));
                assert!(body.contains(WARNING));
                assert!(!body.contains("{{"));
            }
        }
    }

    #[test]
    fn email_embeds_the_brand_image_in_the_html_alternative() {
        let mail = OtpEmail::render(OtpPurpose::VerifyEmail, "012345").unwrap();
        let cid = mail.logo_id.clone();
        assert!(mail.html.contains(&format!("cid:{cid}")));
        assert!(!mail.html.contains("https://"));
        let mime = String::from_utf8(mail.into_body().formatted()).unwrap();
        for part in [
            "multipart/alternative",
            "text/plain",
            "multipart/related",
            "text/html",
            "image/png",
            "Content-Disposition: inline",
        ] {
            assert!(mime.contains(part), "{part}");
        }
        assert!(mime.contains(&format!("<{cid}>")));
    }

    #[test]
    fn invalid_codes_cannot_be_inserted_into_the_template() {
        for code in ["", "12345", "1234567", "<html>", "123 45"] {
            assert!(OtpEmail::render(OtpPurpose::LoginOtp, code).is_err());
        }
    }
}
