//! Native 100% free & offline OS speech synthesis (Windows WinRT OneCore `SpeechSynthesizer`).
//!
//! Why native WinRT instead of relying solely on WebView2 `window.speechSynthesis`:
//! - On Windows 10/11, modern language voices installed through Windows Settings (including
//!   **Microsoft Andika — Bahasa Indonesia**) live in Windows OneCore (`Speech_OneCore`), which
//!   Chromium/WebView2's legacy SAPI5 `window.speechSynthesis` often does NOT enumerate.
//! - Using `Windows.Media.SpeechSynthesis.SpeechSynthesizer` directly in Rust exposes every
//!   installed OneCore/Natural voice, streams crisp WAV bytes directly to `<audio>`, and stays
//!   100% offline with zero external dependencies or API keys.

use yomiri_models::{YomiriError, YomiriResult, SystemVoiceInfo};

const MAX_SPEECH_CHARS: usize = 4_000;

/// Lists all offline system speech voices installed on this OS.
#[must_use]
pub fn list_system_voices() -> Vec<SystemVoiceInfo> {
    #[cfg(target_os = "windows")]
    {
        winrt_speech::list_voices()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Synthesizes text to WAV bytes using the OS native offline speech engine.
pub fn synthesize_speech_wav(
    text: &str,
    voice_id: Option<&str>,
    rate: f64,
) -> YomiriResult<Vec<u8>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(YomiriError::ValidationError(
            "Teks untuk dibacakan tidak boleh kosong.".to_string(),
        ));
    }
    let clipped: String = trimmed.chars().take(MAX_SPEECH_CHARS).collect();
    let clamped_rate = if rate.is_finite() {
        rate.clamp(0.5, 2.5)
    } else {
        1.0
    };

    #[cfg(target_os = "windows")]
    {
        winrt_speech::synthesize_wav(&clipped, voice_id, clamped_rate)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (clipped, voice_id, clamped_rate);
        Err(YomiriError::UnsupportedFormat(
            "Sintesis suara sistem native hanya tersedia di Windows.".to_string(),
        ))
    }
}

/// Opens the OS speech/voice installation settings so users can add Indonesian or other voices.
pub fn open_os_speech_settings() -> YomiriResult<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:speech"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal membuka pengaturan suara Windows: {e}"))
            })?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.Accessibility-Settings.extension?SpokenContent")
            .spawn()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal membuka pengaturan suara macOS: {e}"))
            })?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Err(YomiriError::ServiceError(
            "Buka pengaturan bahasa & suara sistem Anda untuk menambah suara baru.".to_string(),
        ))
    }
}

#[cfg(any(target_os = "windows", test))]
fn clean_display_name(raw: &str) -> String {
    let stripped = raw
        .strip_prefix("Microsoft ")
        .unwrap_or(raw)
        .replace(" Desktop", "")
        .replace(" Mobile", "");
    stripped.trim().to_string()
}

#[cfg(any(target_os = "windows", test))]
fn voice_lang_priority(lang: &str) -> u8 {
    let lower = lang.to_ascii_lowercase();
    if lower.starts_with("id") {
        0
    } else if lower.starts_with("ms") {
        1
    } else if lower.starts_with("en") {
        2
    } else {
        3
    }
}

#[cfg(target_os = "windows")]
mod winrt_speech {
    use std::sync::OnceLock;

    use yomiri_models::{YomiriError, YomiriResult, SystemVoiceInfo};
    use windows::{
        Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender},
        Storage::Streams::DataReader,
        Win32::System::Com::{COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx},
        core::HSTRING,
    };

    use super::{clean_display_name, voice_lang_priority};

    /// Pins Windows COM MTA for the process lifetime so cached WinRT activation factories never dangle.
    fn ensure_mta() {
        static PINNED: OnceLock<()> = OnceLock::new();
        PINNED.get_or_init(|| unsafe {
            let _ = CoIncrementMTAUsage();
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        });
    }

    pub fn list_voices() -> Vec<SystemVoiceInfo> {
        ensure_mta();
        let default_id = SpeechSynthesizer::DefaultVoice()
            .ok()
            .and_then(|v| v.Id().ok())
            .map(|s| s.to_string())
            .unwrap_or_default();

        let Ok(all) = SpeechSynthesizer::AllVoices() else {
            return Vec::new();
        };

        let mut out = Vec::new();
        for voice in all {
            let Ok(id) = voice.Id() else { continue };
            let id_str = id.to_string();
            let display = voice
                .DisplayName()
                .map(|s| s.to_string())
                .unwrap_or_else(|_| id_str.clone());
            let lang = voice
                .Language()
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "en-US".to_string());
            let gender = match voice.Gender() {
                Ok(VoiceGender::Female) => "female",
                Ok(VoiceGender::Male) => "male",
                _ => "neutral",
            };
            out.push(SystemVoiceInfo {
                is_default: id_str == default_id,
                id: id_str,
                name: clean_display_name(&display),
                lang,
                gender: gender.to_string(),
            });
        }

        out.sort_by(|a, b| {
            voice_lang_priority(&a.lang)
                .cmp(&voice_lang_priority(&b.lang))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out
    }

    pub fn synthesize_wav(text: &str, voice_id: Option<&str>, rate: f64) -> YomiriResult<Vec<u8>> {
        ensure_mta();
        let synth = SpeechSynthesizer::new().map_err(|e| {
            YomiriError::ServiceError(format!("Gagal menyiapkan suara perangkat: {e}"))
        })?;

        if let Some(target_id) = voice_id.filter(|v| !v.trim().is_empty())
            && let Ok(all) = SpeechSynthesizer::AllVoices()
        {
            for v in all {
                if v.Id().map(|s| s.to_string()).ok().as_deref() == Some(target_id) {
                    let _ = synth.SetVoice(&v);
                    break;
                }
            }
        }

        if let Ok(opts) = synth.Options() {
            let _ = opts.SetSpeakingRate(rate);
        }

        let stream = synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))
            .map_err(|e| YomiriError::ServiceError(format!("Gagal memulai pembuatan suara: {e}")))?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal menghasilkan suara pada kalimat ini: {e}"))
            })?;

        let size_u64 = stream.Size().map_err(|e| {
            YomiriError::ServiceError(format!("Gagal membaca ukuran aliran suara: {e}"))
        })?;
        let size = u32::try_from(size_u64).map_err(|_| {
            YomiriError::ServiceError("Ukuran audio kalimat terlalu besar.".to_string())
        })?;
        if size == 0 {
            return Err(YomiriError::ServiceError(
                "Suara perangkat tidak menghasilkan audio.".to_string(),
            ));
        }

        let reader = DataReader::CreateDataReader(&stream).map_err(|e| {
            YomiriError::ServiceError(format!("Gagal membuka pembaca aliran suara: {e}"))
        })?;
        let loaded = reader
            .LoadAsync(size)
            .map_err(|e| YomiriError::ServiceError(format!("Gagal memuat data suara: {e}")))?
            .join()
            .map_err(|e| YomiriError::ServiceError(format!("Gagal memuat data suara: {e}")))?;

        let mut buf = vec![0u8; loaded as usize];
        reader
            .ReadBytes(&mut buf)
            .map_err(|e| YomiriError::ServiceError(format!("Gagal membaca byte audio: {e}")))?;
        let _ = reader.DetachStream();

        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_microsoft_voice_names_and_prioritizes_indonesian() {
        assert_eq!(clean_display_name("Microsoft Andika Mobile"), "Andika");
        assert_eq!(clean_display_name("Microsoft David Desktop"), "David");
        assert!(voice_lang_priority("id-ID") < voice_lang_priority("en-US"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn lists_and_synthesizes_native_windows_speech_wav() {
        let voices = list_system_voices();
        assert!(
            !voices.is_empty(),
            "Windows should expose at least one OneCore voice"
        );
        let wav = synthesize_speech_wav("Halo dunia dari yomiri.", Some(&voices[0].id), 1.0)
            .expect("native WinRT WAV synthesis should succeed");
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
    }
}
