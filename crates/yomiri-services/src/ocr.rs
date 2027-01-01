//! Native 100% offline local OCR engine (Windows in-process WinRT `OcrEngine` + Tesseract CLI TSV).
//!
//! Guarantees:
//! - Zero cloud upload, zero external servers, zero temporary disk files.
//! - Input validation: non-empty, `<= 20 MiB`, strict PNG/JPEG/BMP/WebP/GIF magic-byte verification.
//! - Concurrency capped via `tokio::sync::Semaphore(2)` to avoid saturating CPU/RAM during batch scans.
//! - Exact word-level normalized (`0.0..=1.0`) bounding boxes for selectable text layers on scanned
//!   PDFs, comic pages (CBZ/CBR/CBT/CB7), and DjVu pages.
//! - CJK horizontal space cleaner removes ONLY `[ \t]+` between two CJK characters while strictly
//!   preserving `\n` line breaks and Latin word spacing.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    process::{Command, Stdio},
    sync::OnceLock,
};

use chrono::Utc;
use tokio::sync::Semaphore;
use yomiri_models::{
    OcrCapabilities, OcrEngineInfo, OcrLangOption, OcrLine, OcrPageResult, OcrWord, YomiriError,
    YomiriResult,
};

const MAX_OCR_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_CONCURRENT_OCR_JOBS: usize = 2;

fn ocr_semaphore() -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| Semaphore::new(MAX_CONCURRENT_OCR_JOBS))
}

/// Validates input image bytes before invoking any native OCR backend.
pub fn validate_ocr_image_bytes(bytes: &[u8]) -> YomiriResult<()> {
    if bytes.is_empty() {
        return Err(YomiriError::ValidationError(
            "Data gambar halaman tidak boleh kosong".to_string(),
        ));
    }
    if bytes.len() > MAX_OCR_IMAGE_BYTES {
        return Err(YomiriError::ValidationError(
            "Ukuran gambar halaman terlalu besar (maksimal 20 MB)".to_string(),
        ));
    }
    if !is_supported_image_magic(bytes) {
        return Err(YomiriError::ValidationError(
            "Format gambar halaman tidak didukung".to_string(),
        ));
    }
    Ok(())
}

fn is_supported_image_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"BM")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

/// Detects available local offline OCR backends and installed languages on this device.
#[must_use]
pub fn detect_ocr_capabilities() -> OcrCapabilities {
    let mut engines = Vec::new();

    #[cfg(target_os = "windows")]
    {
        let langs = winrt_ocr::list_installed_languages();
        let available = !langs.is_empty();
        engines.push(OcrEngineInfo {
            id: "windows-ocr".to_string(),
            label: "Bawaan perangkat".to_string(),
            available,
            offline: true,
            languages: langs,
        });
    }

    if let Some(tess_langs) = probe_tesseract_languages() {
        engines.push(OcrEngineInfo {
            id: "tesseract".to_string(),
            label: "Tambahan lokal".to_string(),
            available: true,
            offline: true,
            languages: tess_langs,
        });
    } else {
        engines.push(OcrEngineInfo {
            id: "tesseract".to_string(),
            label: "Tambahan lokal (belum terpasang)".to_string(),
            available: false,
            offline: true,
            languages: Vec::new(),
        });
    }

    let default_engine = engines.iter().find(|e| e.available).map(|e| e.id.clone());

    let default_lang = engines
        .iter()
        .find(|e| e.available)
        .and_then(|e| {
            e.languages
                .iter()
                .find(|l| l.code.eq_ignore_ascii_case("id") || l.code.starts_with("id-"))
                .or_else(|| {
                    e.languages
                        .iter()
                        .find(|l| l.code.eq_ignore_ascii_case("en-US") || l.code == "eng")
                })
                .or_else(|| e.languages.first())
                .map(|l| l.code.clone())
        })
        .unwrap_or_else(|| "auto".to_string());

    OcrCapabilities {
        engines,
        default_engine,
        default_lang,
    }
}

/// Runs local offline OCR on raw image bytes (PNG/JPEG/BMP/WebP) with concurrency gating.
pub async fn recognize_page_local(
    book_id: String,
    page_index: u32,
    image_bytes: Vec<u8>,
    preferred_engine: Option<String>,
    lang: Option<String>,
) -> YomiriResult<OcrPageResult> {
    validate_ocr_image_bytes(&image_bytes)?;
    let permit = ocr_semaphore().acquire().await.map_err(|_| {
        YomiriError::ServiceError("Layanan pengenalan teks sedang tidak tersedia".to_string())
    })?;

    tokio::task::spawn_blocking(move || {
        // Cancelling the async caller does not stop a blocking OCR thread.
        let _permit = permit;
        recognize_page_blocking(
            book_id,
            page_index,
            &image_bytes,
            preferred_engine.as_deref(),
            lang.as_deref(),
        )
    })
    .await
    .map_err(|e| YomiriError::ServiceError(format!("Gagal memproses pengenalan teks: {e}")))?
}

fn recognize_page_blocking(
    book_id: String,
    page_index: u32,
    image_bytes: &[u8],
    preferred_engine: Option<&str>,
    lang: Option<&str>,
) -> YomiriResult<OcrPageResult> {
    let clean_lang = lang
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"));

    let want_tesseract = preferred_engine.is_some_and(|e| e.eq_ignore_ascii_case("tesseract"));

    if want_tesseract {
        return run_tesseract_tsv(&book_id, page_index, image_bytes, clean_lang);
    }

    #[cfg(target_os = "windows")]
    {
        match winrt_ocr::recognize(&book_id, page_index, image_bytes, clean_lang) {
            Ok(res) => Ok(res),
            Err(win_err) => {
                // Fallback to Tesseract if user didn't explicitly pin windows-ocr and Tesseract is available.
                if preferred_engine.is_none() && probe_tesseract_languages().is_some() {
                    return run_tesseract_tsv(&book_id, page_index, image_bytes, clean_lang);
                }
                Err(win_err)
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if probe_tesseract_languages().is_some() {
            return run_tesseract_tsv(&book_id, page_index, image_bytes, clean_lang);
        }
        Err(YomiriError::ServiceError(
            "Fitur pengenalan teks belum tersedia di perangkat ini.".to_string(),
        ))
    }
}

/// Removes horizontal spaces (`' '` / `'\t'`) strictly between two CJK characters while keeping
/// newlines (`\n`) and Latin/Indonesian word spacing intact.
#[must_use]
pub fn clean_cjk_horizontal_spaces(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if (ch == ' ' || ch == '\t') && !out.is_empty() {
            let prev_cjk = out.chars().last().is_some_and(is_cjk_char);
            if prev_cjk {
                let mut j = i + 1;
                while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t') {
                    j += 1;
                }
                if j < chars.len() && is_cjk_char(chars[j]) {
                    i = j;
                    continue;
                }
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

/// Build normalized text for both native scans and bundled PDF worker results.
pub fn build_plain_text_from_lines(lines: &[OcrLine]) -> String {
    lines
        .iter()
        .map(|l| clean_cjk_horizontal_spaces(&l.text))
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

// ============================================================================
// Windows Native In-Process WinRT OCR (`Windows.Media.Ocr.OcrEngine`)
// ============================================================================

#[cfg(target_os = "windows")]
mod winrt_ocr {
    use std::sync::OnceLock;

    use chrono::Utc;
    use windows::{
        Globalization::Language,
        Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
        Win32::System::Com::CoIncrementMTAUsage,
        core::HSTRING,
    };
    use yomiri_models::{
        OcrLangOption, OcrLine, OcrPageResult, OcrWord, YomiriError, YomiriResult,
    };

    use super::{build_plain_text_from_lines, clean_cjk_horizontal_spaces};

    /// Keeps the Windows Multi-Threaded Apartment alive for the lifetime of the process so
    /// `windows-core`'s global WinRT `FactoryCache` pointers are never invalidated by MTA teardown.
    fn ensure_winrt_mta() {
        static MTA_READY: OnceLock<()> = OnceLock::new();
        MTA_READY.get_or_init(|| {
            // SAFETY: `CoIncrementMTAUsage` safely initializes and pins the process MTA.
            let _ = unsafe { CoIncrementMTAUsage() };
        });
    }

    pub fn list_installed_languages() -> Vec<OcrLangOption> {
        ensure_winrt_mta();
        let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for lang in langs {
            let Ok(tag) = lang.LanguageTag() else {
                continue;
            };
            let label = lang
                .DisplayName()
                .map(|s| s.to_string())
                .unwrap_or_else(|_| tag.to_string());
            out.push(OcrLangOption {
                code: tag.to_string(),
                label,
            });
        }
        out
    }

    pub fn recognize(
        book_id: &str,
        page_index: u32,
        image_bytes: &[u8],
        lang_tag: Option<&str>,
    ) -> YomiriResult<OcrPageResult> {
        ensure_winrt_mta();

        let (engine, effective_lang) = create_winrt_engine(lang_tag)?;

        let stream = InMemoryRandomAccessStream::new().map_err(|e| {
            YomiriError::ServiceError(format!("Gagal menyiapkan gambar halaman: {e}"))
        })?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| {
            YomiriError::ServiceError(format!("Gagal memproses gambar halaman: {e}"))
        })?;
        writer
            .WriteBytes(image_bytes)
            .map_err(|e| YomiriError::ServiceError(format!("Gagal membaca gambar halaman: {e}")))?;
        writer
            .StoreAsync()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal menyimpan sementara gambar halaman: {e}"))
            })?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal memproses gambar halaman: {e}"))
            })?;
        writer
            .FlushAsync()
            .map_err(|e| YomiriError::ServiceError(format!("Gagal memproses gambar halaman: {e}")))?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal memproses gambar halaman: {e}"))
            })?;
        let _ = writer.DetachStream();
        stream
            .Seek(0)
            .map_err(|e| YomiriError::ServiceError(format!("Gagal membuka gambar halaman: {e}")))?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .map_err(|e| YomiriError::ServiceError(format!("Gagal membuka gambar halaman: {e}")))?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gambar halaman tidak dapat dibuka: {e}"))
            })?;
        let width = decoder
            .PixelWidth()
            .map_err(|_| YomiriError::ValidationError("Ukuran gambar tidak valid".into()))?;
        let height = decoder
            .PixelHeight()
            .map_err(|_| YomiriError::ValidationError("Ukuran gambar tidak valid".into()))?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 32 * 1024 * 1024 {
            return Err(YomiriError::ValidationError(
                "Ukuran gambar tidak valid".into(),
            ));
        }
        let raw_bmp = decoder
            .GetSoftwareBitmapAsync()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal membaca isi gambar halaman: {e}"))
            })?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal membaca isi gambar halaman: {e}"))
            })?;

        let bmp = SoftwareBitmap::Convert(&raw_bmp, BitmapPixelFormat::Bgra8).unwrap_or(raw_bmp);
        let width = u32::try_from(bmp.PixelWidth().unwrap_or(1).max(1)).unwrap_or(1);
        let height = u32::try_from(bmp.PixelHeight().unwrap_or(1).max(1)).unwrap_or(1);
        let w_f = width as f32;
        let h_f = height as f32;

        let ocr_result = engine
            .RecognizeAsync(&bmp)
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal mengenali teks pada halaman: {e}"))
            })?
            .join()
            .map_err(|e| {
                YomiriError::ServiceError(format!("Gagal mengenali teks pada halaman: {e}"))
            })?;

        let mut lines = Vec::new();
        if let Ok(win_lines) = ocr_result.Lines() {
            for wline in win_lines {
                let raw_text = wline.Text().map(|s| s.to_string()).unwrap_or_default();
                let clean_line = clean_cjk_horizontal_spaces(&raw_text);
                let mut words = Vec::new();
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = 0.0f32;
                let mut max_y = 0.0f32;

                if let Ok(win_words) = wline.Words() {
                    for word in win_words {
                        let wtext = word.Text().map(|s| s.to_string()).unwrap_or_default();
                        let Ok(rect) = word.BoundingRect() else {
                            continue;
                        };
                        let x = (rect.X / w_f).clamp(0.0, 1.0);
                        let y = (rect.Y / h_f).clamp(0.0, 1.0);
                        let w = (rect.Width / w_f).clamp(0.0, 1.0);
                        let h = (rect.Height / h_f).clamp(0.0, 1.0);
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max((x + w).min(1.0));
                        max_y = max_y.max((y + h).min(1.0));
                        words.push(OcrWord {
                            text: wtext,
                            x,
                            y,
                            w,
                            h,
                            confidence: 1.0,
                        });
                    }
                }

                let (lx, ly, lw, lh) = if min_x.is_finite() {
                    (
                        min_x,
                        min_y,
                        (max_x - min_x).max(0.0),
                        (max_y - min_y).max(0.0),
                    )
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };

                lines.push(OcrLine {
                    text: clean_line,
                    x: lx,
                    y: ly,
                    w: lw,
                    h: lh,
                    words,
                });
            }
        }

        let plain_text = build_plain_text_from_lines(&lines);
        Ok(OcrPageResult {
            book_id: book_id.to_string(),
            page_index,
            engine: "windows-ocr".to_string(),
            lang: effective_lang,
            width,
            height,
            plain_text,
            lines,
            updated_at: Utc::now(),
        })
    }

    fn create_winrt_engine(lang_tag: Option<&str>) -> YomiriResult<(OcrEngine, String)> {
        if let Some(tag) = lang_tag
            && let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag))
            && OcrEngine::IsLanguageSupported(&lang).unwrap_or(false)
            && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang)
        {
            return Ok((engine, tag.to_string()));
        }

        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            let eff = engine
                .RecognizerLanguage()
                .and_then(|l| l.LanguageTag())
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "auto".to_string());
            return Ok((engine, eff));
        }

        if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
            for lang in langs {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                    let eff = lang
                        .LanguageTag()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|_| "auto".to_string());
                    return Ok((engine, eff));
                }
            }
        }

        Err(YomiriError::ServiceError(
            "Belum ada paket bahasa pengenalan teks yang terpasang di perangkat ini.".to_string(),
        ))
    }
}

// ============================================================================
// Tesseract CLI Stdin->TSV Backend (Zero Temp Files, Cross-Platform)
// ============================================================================

fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

// Drain stdout concurrently with input so neither pipe can block the other.
// The deadline also covers programs that never begin reading their input.
fn run_local_command(
    cmd: &mut Command,
    input: &[u8],
    timeout: std::time::Duration,
    limit: usize,
) -> std::io::Result<Vec<u8>> {
    use std::{io, thread, time::Instant};
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("No stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("No stdout"))?;
    let started = Instant::now();
    thread::scope(|scope| {
        let write = scope.spawn(move || stdin.write_all(input));
        let read = scope.spawn(move || {
            let mut data = Vec::new();
            stdout.take((limit + 1) as u64).read_to_end(&mut data)?;
            if data.len() > limit {
                return Err(io::Error::other("Output limit"));
            }
            Ok(data)
        });
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err(io::Error::other("Local reader failed")),
                Ok(None) if started.elapsed() < timeout => {
                    thread::sleep(std::time::Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
        }
        write
            .join()
            .map_err(|_| io::Error::other("Input failed"))??;
        read.join().map_err(|_| io::Error::other("Output failed"))?
    })
}

fn probe_tesseract_languages() -> Option<Vec<OcrLangOption>> {
    let mut cmd = Command::new("tesseract");
    cmd.arg("--list-langs");
    configure_hidden_command(&mut cmd);
    let out = run_local_command(&mut cmd, &[], std::time::Duration::from_secs(5), 65536).ok()?;
    let stdout = String::from_utf8_lossy(&out);
    let mut langs = Vec::new();
    for line in stdout.lines().skip(1) {
        let code = line.trim();
        if code.is_empty() || code.eq_ignore_ascii_case("osd") {
            continue;
        }
        langs.push(OcrLangOption {
            code: code.to_string(),
            label: code.to_uppercase(),
        });
    }
    Some(langs)
}

fn run_tesseract_tsv(
    book_id: &str,
    page_index: u32,
    image_bytes: &[u8],
    lang: Option<&str>,
) -> YomiriResult<OcrPageResult> {
    let eff_lang = lang
        .filter(|s| {
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-')
        })
        .unwrap_or("eng");

    let mut cmd = Command::new("tesseract");
    cmd.args(["stdin", "stdout", "-l", eff_lang, "--psm", "3", "tsv"]);
    configure_hidden_command(&mut cmd);
    let output = run_local_command(
        &mut cmd,
        image_bytes,
        std::time::Duration::from_secs(90),
        2 * 1024 * 1024,
    )
    .map_err(|_| YomiriError::ServiceError("Halaman belum dapat dibaca".into()))?;
    let tsv = String::from_utf8_lossy(&output);
    let (width, height, lines) = parse_tesseract_tsv(&tsv);
    let plain_text = build_plain_text_from_lines(&lines);

    Ok(OcrPageResult {
        book_id: book_id.to_string(),
        page_index,
        engine: "tesseract".to_string(),
        lang: eff_lang.to_string(),
        width,
        height,
        plain_text,
        lines,
        updated_at: Utc::now(),
    })
}

/// Parses Tesseract TSV output into `(page_width, page_height, Vec<OcrLine>)` with normalized `0..1` boxes.
#[must_use]
pub fn parse_tesseract_tsv(tsv: &str) -> (u32, u32, Vec<OcrLine>) {
    let mut page_w = 0u32;
    let mut page_h = 0u32;

    type LineKey = (u32, u32, u32);
    type RawTsvWord = (String, f32, f32, f32, f32, f32);
    let mut grouped: BTreeMap<LineKey, Vec<RawTsvWord>> = BTreeMap::new();

    if tsv.len() > 2 * 1024 * 1024 {
        return (0, 0, Vec::new());
    }
    // A single page record establishes the coordinate frame. A malformed word
    // cannot expand it, move to the origin or leak into another physical page.
    for (index, line) in tsv.lines().enumerate() {
        if index >= 24000 {
            return (0, 0, Vec::new());
        }
        let cols: Vec<&str> = line.splitn(12, '\t').collect();
        if cols.len() != 12 || cols[1] != "1" {
            continue;
        }
        if cols[0] == "1" {
            let (Ok(w), Ok(h)) = (cols[8].parse::<u32>(), cols[9].parse::<u32>()) else {
                return (0, 0, Vec::new());
            };
            if page_w > 0 || w == 0 || h == 0 || cols[6] != "0" || cols[7] != "0" {
                return (0, 0, Vec::new());
            }
            page_w = w;
            page_h = h;
            continue;
        }
        if cols[0] != "5" || page_w == 0 {
            continue;
        }
        let text = cols[11].trim();
        if text.is_empty() || text.chars().any(char::is_control) {
            continue;
        }
        let (Ok(block), Ok(par), Ok(line_no), Ok(_word)) = (
            cols[2].parse::<u32>(),
            cols[3].parse::<u32>(),
            cols[4].parse::<u32>(),
            cols[5].parse::<u32>(),
        ) else {
            continue;
        };
        let (Ok(left), Ok(top), Ok(w), Ok(h), Ok(conf)) = (
            cols[6].parse::<u32>(),
            cols[7].parse::<u32>(),
            cols[8].parse::<u32>(),
            cols[9].parse::<u32>(),
            cols[10].parse::<f32>(),
        ) else {
            continue;
        };
        if w == 0
            || h == 0
            || w > page_w
            || h > page_h
            || left > page_w - w
            || top > page_h - h
            || !(0.0..=100.0).contains(&conf)
        {
            continue;
        }
        grouped.entry((block, par, line_no)).or_default().push((
            text.to_string(),
            left as f32,
            top as f32,
            w as f32,
            h as f32,
            conf / 100.0,
        ));
    }

    let w_f = page_w.max(1) as f32;
    let h_f = page_h.max(1) as f32;
    let mut lines = Vec::with_capacity(grouped.len());

    for (_, raw_words) in grouped {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = 0.0f32;
        let mut max_y = 0.0f32;
        let mut words = Vec::with_capacity(raw_words.len());
        let mut texts = Vec::with_capacity(raw_words.len());

        for (text, left, top, w, h, confidence) in raw_words {
            let nx = (left / w_f).clamp(0.0, 1.0);
            let ny = (top / h_f).clamp(0.0, 1.0);
            let nw = (w / w_f).clamp(0.0, 1.0);
            let nh = (h / h_f).clamp(0.0, 1.0);
            min_x = min_x.min(nx);
            min_y = min_y.min(ny);
            max_x = max_x.max((nx + nw).min(1.0));
            max_y = max_y.max((ny + nh).min(1.0));
            texts.push(text.clone());
            words.push(OcrWord {
                text,
                x: nx,
                y: ny,
                w: nw,
                h: nh,
                confidence,
            });
        }

        let joined = clean_cjk_horizontal_spaces(&texts.join(" "));
        lines.push(OcrLine {
            text: joined,
            x: if min_x.is_finite() { min_x } else { 0.0 },
            y: if min_y.is_finite() { min_y } else { 0.0 },
            w: if min_x.is_finite() {
                (max_x - min_x).max(0.0)
            } else {
                0.0
            },
            h: if min_y.is_finite() {
                (max_y - min_y).max(0.0)
            } else {
                0.0
            },
            words,
        });
    }

    (page_w, page_h, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_cjk_horizontal_spaces_preserves_newlines_and_latin() {
        let raw = "中 文 测 试\nHello world\n日 本 語\tテキスト";
        let cleaned = clean_cjk_horizontal_spaces(raw);
        assert_eq!(cleaned, "中文测试\nHello world\n日本語テキスト");
    }

    #[test]
    fn rejects_invalid_or_empty_image_bytes() {
        assert!(validate_ocr_image_bytes(&[]).is_err());
        assert!(validate_ocr_image_bytes(b"not an image").is_err());
        assert!(
            validate_ocr_image_bytes(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).is_ok()
        );
        assert!(validate_ocr_image_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]).is_ok());
    }

    #[test]
    fn accepts_worker_tsv_without_heading_and_skips_invalid_geometry() {
        let raw = "1\t1\t0\t0\t0\t0\t0\t0\t800\t1200\t-1\t\n5\t1\t1\t1\t1\t1\t80\t120\t32\t20\t95\tBuku\n5\t1\t1\t1\t1\t2\tNaN\t120\t32\t20\t95\tinvalid";
        let (w, h, lines) = parse_tesseract_tsv(raw);
        assert_eq!((w, h), (800, 1200));
        assert_eq!(build_plain_text_from_lines(&lines), "Buku");
        assert_eq!(lines[0].x, 0.1);
    }

    #[test]
    fn parses_tesseract_tsv_into_normalized_boxes() {
        let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
1\t1\t0\t0\t0\t0\t0\t0\t1000\t2000\t-1\t
5\t1\t1\t1\t1\t1\t100\t200\t200\t40\t96\tHalo
5\t1\t1\t1\t1\t2\t320\t200\t250\t40\t94\tDunia";
        let (w, h, lines) = parse_tesseract_tsv(tsv);
        assert_eq!((w, h), (1000, 2000));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Halo Dunia");
        assert_eq!(lines[0].words.len(), 2);
        assert!((lines[0].words[0].x - 0.1).abs() < 0.001);
        assert!((lines[0].words[0].y - 0.1).abs() < 0.001);
    }

    #[test]
    fn malformed_words_cannot_redefine_the_page_or_inject_other_pages() {
        let raw = concat!(
            "1\t1\t0\t0\t0\t0\t0\t0\t100\t80\t-1\t\n",
            "5\t1\t1\t1\t1\t1\t12\t4\t14\t9\t95\tHalo\n",
            "5\t1\t1\t1\t1\t2\t98\t2\t20\t8\t90\toverflow\n",
            "5\t1\t1\t1\t1\t3\tbad\t10\t32\t20\t95\tinvalid\n",
            "5\t1\t1\t1\t1\t4\t4\t10\t32\t20\t200\tinvalid\n",
            "5\t2\t1\t1\t1\t5\t2\t5\t14\t9\t95\tother\n",
        );
        let (w, h, lines) = parse_tesseract_tsv(raw);
        assert_eq!((w, h), (100, 80));
        assert_eq!(build_plain_text_from_lines(&lines), "Halo");
        assert!(
            parse_tesseract_tsv(&raw[raw.find('\n').unwrap()..])
                .2
                .is_empty()
        );
    }

    #[test]
    fn local_process_output_and_deadlines_are_bounded() {
        use std::time::Duration;
        let exe = std::env::current_exe().unwrap();
        let command = || {
            let mut cmd = Command::new(&exe);
            cmd.arg("--list");
            configure_hidden_command(&mut cmd);
            cmd
        };
        let output =
            run_local_command(&mut command(), &[], Duration::from_secs(10), 65536).unwrap();
        assert!(!output.is_empty());
        assert!(run_local_command(&mut command(), &[], Duration::from_secs(10), 1).is_err());
        let mut cmd = Command::new(exe);
        cmd.args(["--exact", "ocr::tests::wait_for_scan_timeout", "--ignored"]);
        configure_hidden_command(&mut cmd);
        assert_eq!(
            run_local_command(&mut cmd, &[0; 65536], Duration::from_millis(80), 65536)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::TimedOut
        );
    }

    #[test]
    #[ignore = "subprocess used by local_process_output_and_deadlines_are_bounded"]
    fn wait_for_scan_timeout() {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }

    #[tokio::test]
    async fn probes_capabilities_and_executes_live_local_ocr_smoke_test() {
        let caps = detect_ocr_capabilities();
        assert!(!caps.engines.is_empty());

        #[cfg(target_os = "windows")]
        {
            let win_engine = caps.engines.iter().find(|e| e.id == "windows-ocr").unwrap();
            assert!(
                win_engine.available,
                "Expected Windows WinRT OCR engine to be available on Windows host"
            );
            // Minimal valid 16x16 white BMP (54-byte header + 1024-byte BGRA pixel rows)
            let w: u32 = 16;
            let h: u32 = 16;
            let pixel_bytes = (w * h * 4) as usize;
            let total_size = 54 + pixel_bytes;
            let mut bmp = vec![0u8; total_size];
            bmp[0..2].copy_from_slice(b"BM");
            bmp[2..6].copy_from_slice(&(total_size as u32).to_le_bytes());
            bmp[10..14].copy_from_slice(&(54u32).to_le_bytes());
            bmp[14..18].copy_from_slice(&(40u32).to_le_bytes());
            bmp[18..22].copy_from_slice(&(w as i32).to_le_bytes());
            bmp[22..26].copy_from_slice(&(h as i32).to_le_bytes());
            bmp[26..28].copy_from_slice(&(1u16).to_le_bytes());
            bmp[28..30].copy_from_slice(&(32u16).to_le_bytes());
            bmp[54..].fill(0xFF);

            let res = recognize_page_local(
                "smoke-book".to_string(),
                0,
                bmp,
                Some("windows-ocr".to_string()),
                None,
            )
            .await
            .expect("Windows WinRT OCR should process a valid BMP cleanly");
            assert_eq!(res.engine, "windows-ocr");
            assert_eq!((res.width, res.height), (16, 16));
        }
    }
}
