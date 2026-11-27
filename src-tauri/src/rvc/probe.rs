//! Media probing via FFprobe (with FFmpeg header-inspection fallback) and local folder scanning.
//!
//! All media detection inspects actual binary container headers and stream metadata
//! rather than trusting filename extensions.

use super::models::{
    natural_cmp, AudioTrackInfo, MediaProbeResult, SUPPORTED_AUDIO_EXTENSIONS,
    SUPPORTED_VIDEO_EXTENSIONS,
};
use crate::utils::ffmpeg_progress::parse_hhmmss;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::process::Command as AsyncCommand;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Resolves the `ffprobe` executable path if available.
///
/// Search order:
/// 1. Sibling `ffprobe` / `ffprobe.exe` in the same directory as `ffmpeg_path`
/// 2. System `PATH` lookup for `ffprobe` / `ffprobe.exe`
pub fn resolve_ffprobe_path(ffmpeg_path: &Path) -> Option<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };

    if let Some(parent) = ffmpeg_path.parent() {
        let sibling = parent.join(bin_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Resolves a usable `ffmpeg` binary path: prefers the app-managed `ffmpeg_path`,
/// falling back to `ffmpeg` on system `PATH` when the app-managed binary is absent
/// (e.g. during headless tests or portable runs where user already has system FFmpeg).
pub fn resolve_usable_ffmpeg_path(app_ffmpeg_path: &Path) -> Option<PathBuf> {
    if app_ffmpeg_path.is_file() {
        return Some(app_ffmpeg_path.to_path_buf());
    }
    let bin_name = if cfg!(target_os = "windows") {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct FfprobeJson {
    #[serde(default)]
    format: Option<FfprobeFormat>,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    #[serde(default)]
    format_name: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    index: usize,
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    sample_rate: Option<String>,
    #[serde(default)]
    channels: Option<u16>,
    #[serde(default)]
    channel_layout: Option<String>,
    #[serde(default)]
    bit_rate: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    tags: Option<FfprobeStreamTags>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStreamTags {
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

/// Probes a local media file using `ffprobe -print_format json` when available,
/// falling back to `ffmpeg -hide_banner -i` stderr header inspection otherwise.
///
/// Uses argument arrays exclusively (never shell concatenation) so Chinese characters,
/// spaces, quotes, and special path characters are always handled safely.
pub async fn probe_media_file(
    ffmpeg_path: &Path,
    input_path: &Path,
) -> Result<MediaProbeResult, String> {
    if !input_path.exists() {
        return Err(format!("ERR::RVC_FILE_NOT_FOUND: {}", input_path.display()));
    }
    let metadata = std::fs::metadata(input_path)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: cannot stat file: {e}"))?;
    let file_size_bytes = metadata.len();
    let file_name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| input_path.to_string_lossy().into_owned());

    if let Some(ffprobe_bin) = resolve_ffprobe_path(ffmpeg_path) {
        if let Ok(result) =
            probe_with_ffprobe(&ffprobe_bin, input_path, &file_name, file_size_bytes).await
        {
            return Ok(result);
        }
    }

    let usable_ffmpeg = resolve_usable_ffmpeg_path(ffmpeg_path)
        .ok_or_else(|| "ERR::RVC_FFMPEG_NOT_FOUND".to_string())?;
    probe_with_ffmpeg_fallback(&usable_ffmpeg, input_path, &file_name, file_size_bytes).await
}

/// Runs `ffprobe -v quiet -print_format json -show_format -show_streams <path>`.
async fn probe_with_ffprobe(
    ffprobe_path: &Path,
    input_path: &Path,
    file_name: &str,
    file_size_bytes: u64,
) -> Result<MediaProbeResult, String> {
    let mut cmd = AsyncCommand::new(ffprobe_path);
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ]);
    cmd.arg(input_path);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("ERR::RVC_PROBE_FAILED: spawn ffprobe: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "ERR::RVC_PROBE_FAILED: ffprobe exited with {:?}",
            output.status.code()
        ));
    }

    parse_ffprobe_json(&output.stdout, input_path, file_name, file_size_bytes)
}

/// Pure parser for FFprobe JSON output (unit-testable without spawning processes).
pub(crate) fn parse_ffprobe_json(
    stdout: &[u8],
    input_path: &Path,
    file_name: &str,
    file_size_bytes: u64,
) -> Result<MediaProbeResult, String> {
    let parsed: FfprobeJson =
        serde_json::from_slice(stdout).map_err(|e| format!("ERR::RVC_PROBE_PARSE_FAILED: {e}"))?;

    let container_format = parsed
        .format
        .as_ref()
        .and_then(|f| f.format_name.as_deref())
        .map(normalize_container_name)
        .unwrap_or_else(|| "unknown".to_string());

    let format_duration = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d >= 0.0);

    let size_from_probe = parsed
        .format
        .as_ref()
        .and_then(|f| f.size.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(file_size_bytes);

    let mut has_video = false;
    let mut audio_tracks = Vec::new();
    let mut audio_idx = 0usize;

    for stream in &parsed.streams {
        match stream.codec_type.as_deref() {
            Some("video") => {
                // Exclude attached cover art images (mjpeg/png single-frame thumbnails in mp3/m4a/flac)
                let codec = stream.codec_name.as_deref().unwrap_or("");
                if !matches!(codec, "mjpeg" | "png" | "bmp" | "webp") {
                    has_video = true;
                }
            }
            Some("audio") => {
                let sample_rate = stream
                    .sample_rate
                    .as_deref()
                    .and_then(|s| s.parse::<u32>().ok());
                let bit_rate = stream
                    .bit_rate
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok());
                let duration_sec = stream
                    .duration
                    .as_deref()
                    .and_then(|d| d.parse::<f64>().ok())
                    .filter(|d| d.is_finite() && *d >= 0.0);
                audio_tracks.push(AudioTrackInfo {
                    stream_index: stream.index,
                    audio_index: audio_idx,
                    codec_name: stream
                        .codec_name
                        .clone()
                        .unwrap_or_else(|| "unknown".to_string()),
                    sample_rate,
                    channels: stream.channels,
                    channel_layout: stream.channel_layout.clone(),
                    bit_rate,
                    duration_sec,
                    language: stream.tags.as_ref().and_then(|t| t.language.clone()),
                    title: stream.tags.as_ref().and_then(|t| t.title.clone()),
                });
                audio_idx += 1;
            }
            _ => {}
        }
    }

    let duration_sec = format_duration
        .or_else(|| audio_tracks.first().and_then(|t| t.duration_sec))
        .unwrap_or(0.0);

    let has_audio = !audio_tracks.is_empty();
    let primary = audio_tracks.first();

    Ok(MediaProbeResult {
        path: input_path.to_string_lossy().into_owned(),
        file_name: file_name.to_string(),
        container_format,
        file_size_bytes: size_from_probe.max(file_size_bytes),
        duration_sec,
        has_video,
        has_audio,
        primary_audio_codec: primary.map(|t| t.codec_name.clone()),
        sample_rate: primary.and_then(|t| t.sample_rate),
        channels: primary.and_then(|t| t.channels),
        audio_tracks,
        error: if has_audio {
            None
        } else {
            Some("ERR::RVC_NO_AUDIO_TRACK".to_string())
        },
    })
}

/// Fallback media inspection via `ffmpeg -hide_banner -i <path>` when `ffprobe` is absent.
async fn probe_with_ffmpeg_fallback(
    ffmpeg_path: &Path,
    input_path: &Path,
    file_name: &str,
    file_size_bytes: u64,
) -> Result<MediaProbeResult, String> {
    let mut cmd = AsyncCommand::new(ffmpeg_path);
    cmd.args(["-hide_banner", "-i"]);
    cmd.arg(input_path);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("ERR::RVC_PROBE_FAILED: spawn ffmpeg: {e}"))?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    parse_ffmpeg_probe_stderr(&stderr, input_path, file_name, file_size_bytes)
}

/// Parses `ffmpeg -hide_banner -i` stderr into [`MediaProbeResult`].
pub(crate) fn parse_ffmpeg_probe_stderr(
    stderr: &str,
    input_path: &Path,
    file_name: &str,
    file_size_bytes: u64,
) -> Result<MediaProbeResult, String> {
    let mut container_format = None;
    let mut duration_sec = 0.0f64;
    let mut has_video = false;
    let mut audio_tracks = Vec::new();
    let mut audio_idx = 0usize;
    let mut stream_idx = 0usize;

    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Input #0, ") {
            if let Some(from_idx) = rest.find(", from ") {
                container_format = Some(normalize_container_name(&rest[..from_idx]));
            }
        } else if let Some(idx) = trimmed.find("Duration:") {
            let rest = &trimmed[idx + "Duration:".len()..];
            if let Some(token) = rest.trim().split([',', ' ']).next() {
                if let Some(secs) = parse_hhmmss(token) {
                    duration_sec = secs;
                }
            }
        } else if trimmed.starts_with("Stream #0:") {
            let cur_stream = stream_idx;
            stream_idx += 1;

            if trimmed.contains(": Video:") && !trimmed.contains("(attached pic)") {
                has_video = true;
            } else if let Some(pos) = trimmed.find(": Audio:") {
                let after = trimmed[pos + ": Audio:".len()..].trim();
                let parts: Vec<&str> = after.split(',').map(|s| s.trim()).collect();
                let codec_name = parts
                    .first()
                    .and_then(|s| s.split_whitespace().next())
                    .unwrap_or("unknown")
                    .to_string();
                let sample_rate = parts.iter().find_map(|p| {
                    p.strip_suffix(" Hz")
                        .and_then(|num| num.trim().parse::<u32>().ok())
                });
                let (channels, channel_layout) = parts
                    .iter()
                    .find_map(|p| parse_channel_layout_token(p))
                    .unwrap_or((None, None));

                audio_tracks.push(AudioTrackInfo {
                    stream_index: cur_stream,
                    audio_index: audio_idx,
                    codec_name,
                    sample_rate,
                    channels,
                    channel_layout,
                    bit_rate: None,
                    duration_sec: if duration_sec > 0.0 {
                        Some(duration_sec)
                    } else {
                        None
                    },
                    language: None,
                    title: None,
                });
                audio_idx += 1;
            }
        }
    }

    let Some(container_format) = container_format else {
        return Err("ERR::RVC_UNSUPPORTED_OR_CORRUPT_MEDIA".to_string());
    };

    let has_audio = !audio_tracks.is_empty();
    let primary = audio_tracks.first();

    Ok(MediaProbeResult {
        path: input_path.to_string_lossy().into_owned(),
        file_name: file_name.to_string(),
        container_format,
        file_size_bytes,
        duration_sec,
        has_video,
        has_audio,
        primary_audio_codec: primary.map(|t| t.codec_name.clone()),
        sample_rate: primary.and_then(|t| t.sample_rate),
        channels: primary.and_then(|t| t.channels),
        audio_tracks,
        error: if has_audio {
            None
        } else {
            Some("ERR::RVC_NO_AUDIO_TRACK".to_string())
        },
    })
}

fn parse_channel_layout_token(token: &str) -> Option<(Option<u16>, Option<String>)> {
    let lower = token.trim().to_ascii_lowercase();
    match lower.as_str() {
        "mono" => Some((Some(1), Some("mono".to_string()))),
        "stereo" => Some((Some(2), Some("stereo".to_string()))),
        "2.1" => Some((Some(3), Some("2.1".to_string()))),
        "quad" | "4.0" => Some((Some(4), Some(lower))),
        "5.0" | "5.0(side)" => Some((Some(5), Some(lower))),
        "5.1" | "5.1(side)" => Some((Some(6), Some(lower))),
        "7.1" => Some((Some(8), Some("7.1".to_string()))),
        _ => {
            if let Some(num) = lower.strip_suffix(" channels") {
                num.trim()
                    .parse::<u16>()
                    .ok()
                    .map(|c| (Some(c), Some(lower)))
            } else {
                None
            }
        }
    }
}

/// Normalizes FFprobe's comma-separated demuxer names (e.g. `mov,mp4,m4a,3gp,3g2,mj2`)
/// into a clean, readable container label.
pub(crate) fn normalize_container_name(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.contains("mp4") || lower.contains("m4a") || lower.starts_with("mov,") {
        "mp4/m4a".to_string()
    } else if lower.contains("matroska") && lower.contains("webm") {
        "mkv/webm".to_string()
    } else if lower.contains("matroska") {
        "mkv".to_string()
    } else if lower.contains("webm") {
        "webm".to_string()
    } else if lower == "wav" {
        "wav".to_string()
    } else if lower == "mp3" {
        "mp3".to_string()
    } else if lower == "flac" {
        "flac".to_string()
    } else if lower == "ogg" {
        "ogg".to_string()
    } else if lower == "flv" {
        "flv".to_string()
    } else if lower == "avi" {
        "avi".to_string()
    } else if lower == "aac" || lower == "adts" {
        "aac".to_string()
    } else {
        lower
            .split(',')
            .next()
            .unwrap_or("unknown")
            .trim()
            .to_string()
    }
}

/// Checks whether a path's extension belongs to the supported local video or audio list.
pub fn is_supported_media_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_VIDEO_EXTENSIONS.contains(&lower.as_str())
        || SUPPORTED_AUDIO_EXTENSIONS.contains(&lower.as_str())
}

/// Scans a local folder for supported media files, sorted by natural numeric filename order.
pub fn scan_local_folder(dir: &Path, recursive: bool) -> Result<Vec<PathBuf>, String> {
    if !dir.is_dir() {
        return Err(format!("ERR::RVC_DIR_NOT_FOUND: {}", dir.display()));
    }
    let mut results = Vec::new();
    collect_media_files(dir, recursive, &mut results)?;
    results.sort_by(|a, b| {
        let a_str = a.to_string_lossy();
        let b_str = b.to_string_lossy();
        natural_cmp(&a_str, &b_str)
    });
    Ok(results)
}

fn collect_media_files(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: read_dir {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                collect_media_files(&path, recursive, out)?;
            }
        } else if path.is_file() && is_supported_media_extension(&path) {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ffprobe_json_extracts_audio_tracks_and_metadata() {
        let sample = br#"{
            "format": {
                "format_name": "mov,mp4,m4a,3gp,3g2,mj2",
                "duration": "123.456",
                "size": "456789"
            },
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "h264" },
                {
                    "index": 1,
                    "codec_type": "audio",
                    "codec_name": "aac",
                    "sample_rate": "44100",
                    "channels": 2,
                    "channel_layout": "stereo",
                    "bit_rate": "192000",
                    "tags": { "language": "chi", "title": "Main Vocal" }
                },
                {
                    "index": 2,
                    "codec_type": "audio",
                    "codec_name": "opus",
                    "sample_rate": "48000",
                    "channels": 1,
                    "channel_layout": "mono"
                }
            ]
        }"#;
        let res = parse_ffprobe_json(
            sample,
            Path::new("/tmp/中文 视频.mp4"),
            "中文 视频.mp4",
            456789,
        )
        .unwrap();
        assert!(res.has_video);
        assert!(res.has_audio);
        assert_eq!(res.container_format, "mp4/m4a");
        assert!((res.duration_sec - 123.456).abs() < 1e-6);
        assert_eq!(res.audio_tracks.len(), 2);
        assert_eq!(res.primary_audio_codec.as_deref(), Some("aac"));
        assert_eq!(res.sample_rate, Some(44100));
        assert_eq!(res.channels, Some(2));
        assert_eq!(res.audio_tracks[0].title.as_deref(), Some("Main Vocal"));
        assert_eq!(res.audio_tracks[1].audio_index, 1);
        assert!(res.error.is_none());
    }

    #[test]
    fn parse_ffprobe_json_flags_silent_video() {
        let sample = br#"{
            "format": { "format_name": "mp4", "duration": "10.0", "size": "1000" },
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "h264" }
            ]
        }"#;
        let res = parse_ffprobe_json(sample, Path::new("silent.mp4"), "silent.mp4", 1000).unwrap();
        assert!(res.has_video);
        assert!(!res.has_audio);
        assert_eq!(res.error.as_deref(), Some("ERR::RVC_NO_AUDIO_TRACK"));
    }

    #[test]
    fn parse_ffmpeg_stderr_fallback_reads_audio_specs() {
        let stderr = "\
Input #0, wav, from 'voice_01.wav':
  Duration: 00:00:05.50, bitrate: 768 kb/s
  Stream #0:0: Audio: pcm_s16le ([1][0][0][0] / 0x0001), 48000 Hz, mono, s16, 768 kb/s
";
        let res =
            parse_ffmpeg_probe_stderr(stderr, Path::new("voice_01.wav"), "voice_01.wav", 528044)
                .unwrap();
        assert!(!res.has_video);
        assert!(res.has_audio);
        assert_eq!(res.container_format, "wav");
        assert!((res.duration_sec - 5.5).abs() < 1e-6);
        assert_eq!(res.primary_audio_codec.as_deref(), Some("pcm_s16le"));
        assert_eq!(res.sample_rate, Some(48000));
        assert_eq!(res.channels, Some(1));
    }

    #[test]
    fn scan_local_folder_uses_natural_order_and_filters_extensions() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "第10期.mp4",
            "第2期.wav",
            "第1期.mkv",
            "notes.txt",
            "第3期.flac",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let found = scan_local_folder(dir.path(), false).unwrap();
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["第1期.mkv", "第2期.wav", "第3期.flac", "第10期.mp4"]
        );
    }
}
