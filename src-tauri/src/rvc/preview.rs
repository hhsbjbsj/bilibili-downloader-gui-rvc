//! Local audio preview streaming via a token-allowlisted custom URI protocol (`rvc-audio://`).
//!
//! Security: only files explicitly registered via [`PreviewRegistry::register`] can be served.
//! Arbitrary path reads are impossible because requests supply an opaque random token rather
//! than a filesystem path.
//!
//! Compatibility: browser-native audio formats (`.wav`, `.mp3`, `.m4a`, `.aac`, `.flac`, `.ogg`,
//! `.opus`, `.webm`, `.mp4`) are streamed directly with HTTP `206 Partial Content` range support.
//! Non-native containers (`.mkv`, `.avi`, `.flv`, `.mov`, `.m4s`) or secondary audio tracks are
//! quickly remuxed/transcoded into a temporary preview `.wav` file first.

use super::audio_ops::run_ffmpeg_cancellable;
use rand::RngCore;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// In-memory allowlist mapping opaque preview tokens to local audio file paths.
#[derive(Debug, Default)]
pub struct PreviewRegistry {
    entries: Mutex<HashMap<String, PathBuf>>,
}

impl PreviewRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a path and returns an opaque hex token for `rvc-audio://localhost/{token}`.
    pub fn register(&self, path: PathBuf) -> String {
        let mut bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut guard = self.entries.lock().unwrap();
        // Bound registry size to avoid unbounded growth in long sessions.
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(token.clone(), path);
        token
    }

    /// Resolves a preview token to its registered local file path.
    pub fn resolve(&self, token: &str) -> Option<PathBuf> {
        let guard = self.entries.lock().unwrap();
        guard.get(token).cloned()
    }
}

/// Returns `true` if WebView2 / Chromium `<audio>` can play the container directly.
pub fn is_browser_playable_audio(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "wav" | "mp3" | "m4a" | "ogg" | "opus" | "flac" | "webm" | "mp4" | "aac"
    )
}

/// Guesses a MIME content type for audio playback responses.
pub fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        Some("m4a") | Some("mp4") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("flac") => "audio/flac",
        Some("ogg") => "audio/ogg",
        Some("opus") => "audio/opus",
        Some("webm") => "audio/webm",
        _ => "application/octet-stream",
    }
}

/// Prepares a playable local file for in-app `<audio>` preview.
///
/// For directly playable single-track files (`audio_track_index == 0`), returns `input_path`
/// untouched. Otherwise extracts the selected track into a temporary WAV preview clip.
pub async fn prepare_preview_file(
    ffmpeg_path: &Path,
    input_path: &Path,
    audio_track_index: usize,
    temp_preview_dir: &Path,
) -> Result<PathBuf, String> {
    if !input_path.exists() {
        return Err(format!("ERR::RVC_FILE_NOT_FOUND: {}", input_path.display()));
    }

    if audio_track_index == 0 && is_browser_playable_audio(input_path) {
        return Ok(input_path.to_path_buf());
    }

    std::fs::create_dir_all(temp_preview_dir)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: create preview dir: {e}"))?;

    // Cache preview by deterministic hash of (path + mtime + track index).
    let mtime = std::fs::metadata(input_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!(
        "{}:{}:{}",
        input_path.to_string_lossy(),
        mtime,
        audio_track_index
    );
    let digest = format!("{:x}", md5::compute(key.as_bytes()));
    let preview_path = temp_preview_dir.join(format!("preview_{digest}.wav"));
    if preview_path.is_file()
        && std::fs::metadata(&preview_path)
            .map(|m| m.len())
            .unwrap_or(0)
            > 44
    {
        return Ok(preview_path);
    }

    let args = vec![
        "-hide_banner".to_string(),
        "-i".to_string(),
        input_path.to_string_lossy().into_owned(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-map".to_string(),
        format!("0:a:{audio_track_index}"),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        "-ar".to_string(),
        "44100".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-f".to_string(),
        "wav".to_string(),
        "-y".to_string(),
        preview_path.to_string_lossy().into_owned(),
    ];

    let cancel = CancellationToken::new();
    run_ffmpeg_cancellable(ffmpeg_path, &args, None, &cancel, |_, _| {}).await?;
    Ok(preview_path)
}

/// Parses an HTTP `Range: bytes=start-end` header into inclusive `(start, end)`.
pub fn parse_byte_range(range_header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = range_header.trim().strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;
    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        let start = total_len.saturating_sub(suffix);
        Some((start, total_len - 1))
    } else {
        let start: u64 = start_str.parse().ok()?;
        if start >= total_len {
            return None;
        }
        let end = if end_str.is_empty() {
            // Stream in reasonable 2 MiB chunks when end is omitted to keep playback snappy.
            (start + 2 * 1024 * 1024 - 1).min(total_len - 1)
        } else {
            end_str.parse::<u64>().ok()?.min(total_len - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

/// Serves a local audio file for a Tauri custom URI scheme (`rvc-audio://`) request.
pub fn handle_rvc_audio_protocol(
    registry: &PreviewRegistry,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let raw_path = request.uri().path().trim_start_matches('/');
    let token = raw_path.split('/').next().unwrap_or("");

    let Some(file_path) = registry.resolve(token) else {
        return tauri::http::Response::builder()
            .status(404)
            .header("Access-Control-Allow-Origin", "*")
            .body(b"Preview token not found".to_vec())
            .unwrap();
    };

    let Ok(mut file) = File::open(&file_path) else {
        return tauri::http::Response::builder()
            .status(404)
            .header("Access-Control-Allow-Origin", "*")
            .body(b"Audio file not found".to_vec())
            .unwrap();
    };

    let total_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mime = mime_type_for_path(&file_path);

    if let Some(range_val) = request.headers().get("range").and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_val, total_len) {
            let chunk_len = (end - start + 1) as usize;
            let mut buf = vec![0u8; chunk_len];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return tauri::http::Response::builder()
                    .status(206)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {start}-{end}/{total_len}"))
                    .header("Content-Length", chunk_len.to_string())
                    .header("Access-Control-Allow-Origin", "*")
                    .body(buf)
                    .unwrap();
            }
        }
    }

    let mut data = Vec::new();
    let _ = file.read_to_end(&mut data);
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", data.len().to_string())
        .header("Access-Control-Allow-Origin", "*")
        .body(data)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_registers_and_resolves_tokens() {
        let reg = PreviewRegistry::new();
        let path = PathBuf::from("/tmp/sample.wav");
        let token = reg.register(path.clone());
        assert_eq!(token.len(), 32);
        assert_eq!(reg.resolve(&token), Some(path));
        assert!(reg.resolve("nonexistent").is_none());
    }

    #[test]
    fn parse_byte_range_handles_open_and_closed_ranges() {
        assert_eq!(parse_byte_range("bytes=0-1023", 5000), Some((0, 1023)));
        assert_eq!(parse_byte_range("bytes=100-", 500), Some((100, 499)));
        assert_eq!(parse_byte_range("bytes=-100", 500), Some((400, 499)));
        assert_eq!(parse_byte_range("bytes=600-700", 500), None);
    }
}
