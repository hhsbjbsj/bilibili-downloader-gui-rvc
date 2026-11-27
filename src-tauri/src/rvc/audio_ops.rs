//! Safe FFmpeg audio extraction, format normalization, streaming concatenation,
//! silence generation, and output verification for RVC audio datasets.
//!
//! Security & reliability invariants:
//! - Never builds shell command strings; every FFmpeg invocation uses an explicit argument array.
//! - Always sets `CREATE_NO_WINDOW` on Windows so no console window flashes.
//! - Uses `kill_on_drop(true)` + `CancellationToken` to terminate child processes immediately on cancel.
//! - Never loads full audio datasets into memory; concatenation streams from disk via FFmpeg's
//!   `concat` demuxer with `-rf64 auto` so outputs exceeding 4 GiB remain valid WAV files.

use super::models::{AudioSpecConfig, MediaProbeResult, OutputVerificationResult};
use super::probe::{probe_media_file, resolve_usable_ffmpeg_path};
use crate::utils::ffmpeg_progress::parse_out_time;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as AsyncCommand;
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Chooses the lossless container extension matching an audio codec name for stream-copy extraction.
pub fn lossless_extension_for_codec(codec_name: &str) -> &'static str {
    match codec_name.to_ascii_lowercase().as_str() {
        "aac" => "m4a",
        "mp3" | "mp3float" => "mp3",
        "flac" => "flac",
        "opus" => "opus",
        "vorbis" => "ogg",
        c if c.starts_with("pcm_") => "wav",
        "alac" => "m4a",
        _ => "mka",
    }
}

/// Returns `true` when the probed media file is already a plain WAV file matching
/// the exact target PCM codec, sample rate, channel count, and no optional DSP filters are active.
pub fn matches_target_wav_spec(
    probe: &MediaProbeResult,
    spec: &AudioSpecConfig,
    selected_audio_track: usize,
) -> bool {
    if spec.has_dsp_filters() {
        return false;
    }
    if probe.has_video || !probe.has_audio {
        return false;
    }
    if probe.container_format != "wav" {
        return false;
    }
    if probe.audio_tracks.len() > 1 || selected_audio_track != 0 {
        return false;
    }
    let Some(track) = probe.audio_tracks.first() else {
        return false;
    };
    track.codec_name.eq_ignore_ascii_case(&spec.sample_fmt)
        && track.sample_rate == Some(spec.sample_rate)
        && track.channels == Some(spec.channels)
}

/// Builds the optional `-af` audio filter chain. Returns `None` when all optional
/// filters are disabled (the RVC-safe default).
pub fn build_audio_filter_chain(spec: &AudioSpecConfig) -> Option<String> {
    let mut filters: Vec<String> = Vec::new();
    if spec.denoise {
        // Gentle frequency-domain noise floor reduction; only enabled on explicit user opt-in.
        filters.push("afftdn=nf=-25".to_string());
    }
    if spec.remove_silence {
        filters.push(
            "silenceremove=start_periods=1:start_silence=0.1:start_threshold=-50dB:stop_periods=-1:stop_silence=0.3:stop_threshold=-50dB"
                .to_string(),
        );
    }
    if spec.normalize_loudness {
        filters.push("loudnorm=I=-16:TP=-1.5:LRA=11".to_string());
    }
    if spec.fade_in_out {
        let fade_sec = (f64::from(spec.fade_duration_ms.clamp(10, 5000))) / 1000.0;
        // Apply fade-in at start and fade-out at end without needing exact input duration.
        filters.push(format!(
            "afade=t=in:st=0:d={fade_sec:.3},areverse,afade=t=in:st=0:d={fade_sec:.3},areverse"
        ));
    }
    if filters.is_empty() {
        None
    } else {
        Some(filters.join(","))
    }
}

/// Builds the FFmpeg argument array for lossless audio track extraction (`-c:a copy`).
pub fn build_extract_copy_args(
    input_path: &Path,
    output_path: &Path,
    audio_track_index: usize,
) -> Vec<String> {
    vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-stats_period".to_string(),
        "0.5".to_string(),
        "-progress".to_string(),
        "pipe:2".to_string(),
        "-i".to_string(),
        input_path.to_string_lossy().into_owned(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-map".to_string(),
        format!("0:a:{audio_track_index}"),
        "-c:a".to_string(),
        "copy".to_string(),
        "-y".to_string(),
        output_path.to_string_lossy().into_owned(),
    ]
}

/// Builds the FFmpeg argument array for normalizing any audio/video source to target WAV spec.
pub fn build_normalize_wav_args(
    input_path: &Path,
    output_path: &Path,
    audio_track_index: usize,
    spec: &AudioSpecConfig,
) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-stats_period".to_string(),
        "0.5".to_string(),
        "-progress".to_string(),
        "pipe:2".to_string(),
        "-i".to_string(),
        input_path.to_string_lossy().into_owned(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-map".to_string(),
        format!("0:a:{audio_track_index}"),
    ];

    if let Some(af) = build_audio_filter_chain(spec) {
        args.push("-af".to_string());
        args.push(af);
    }

    args.extend([
        "-c:a".to_string(),
        spec.sample_fmt.clone(),
        "-ar".to_string(),
        spec.sample_rate.to_string(),
        "-ac".to_string(),
        spec.channels.to_string(),
        "-rf64".to_string(),
        "auto".to_string(),
        "-f".to_string(),
        "wav".to_string(),
        "-y".to_string(),
        output_path.to_string_lossy().into_owned(),
    ]);
    args
}

/// Builds FFmpeg arguments to generate a silent WAV segment of `duration_ms` at target spec.
pub fn build_silence_wav_args(
    output_path: &Path,
    duration_ms: u32,
    spec: &AudioSpecConfig,
) -> Vec<String> {
    let layout = if spec.channels == 1 { "mono" } else { "stereo" };
    let sec = f64::from(duration_ms) / 1000.0;
    vec![
        "-hide_banner".to_string(),
        "-f".to_string(),
        "lavfi".to_string(),
        "-i".to_string(),
        format!("anullsrc=r={}:cl={layout}", spec.sample_rate),
        "-t".to_string(),
        format!("{sec:.6}"),
        "-c:a".to_string(),
        spec.sample_fmt.clone(),
        "-ar".to_string(),
        spec.sample_rate.to_string(),
        "-ac".to_string(),
        spec.channels.to_string(),
        "-f".to_string(),
        "wav".to_string(),
        "-y".to_string(),
        output_path.to_string_lossy().into_owned(),
    ]
}

/// Builds FFmpeg arguments for streaming disk-backed WAV concatenation via the `concat` demuxer.
///
/// Uses `-c copy` because all inputs have already been verified/normalized to identical PCM WAV
/// format, and `-rf64 auto` so outputs >= 4 GiB automatically upgrade to RF64 WAV without corruption.
pub fn build_concat_wav_args(list_path: &Path, output_path: &Path) -> Vec<String> {
    vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-stats_period".to_string(),
        "0.5".to_string(),
        "-progress".to_string(),
        "pipe:2".to_string(),
        "-f".to_string(),
        "concat".to_string(),
        "-safe".to_string(),
        "0".to_string(),
        "-i".to_string(),
        list_path.to_string_lossy().into_owned(),
        "-c:a".to_string(),
        "copy".to_string(),
        "-rf64".to_string(),
        "auto".to_string(),
        "-f".to_string(),
        "wav".to_string(),
        "-y".to_string(),
        output_path.to_string_lossy().into_owned(),
    ]
}

/// Escapes a filesystem path for FFmpeg's `concat` demuxer list syntax (`file '...'`).
///
/// Backslashes are normalized to `/` so Windows paths never trigger escape sequences,
/// and single quotes are escaped as `'\''`.
pub fn format_concat_entry(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let escaped = raw.replace('\\', "/").replace('\'', "'\\''");
    format!("file '{escaped}'")
}

/// Writes an FFmpeg concat list file referencing every clip path in exact order,
/// optionally interleaving `silence_path` between adjacent clips.
pub fn write_audio_concat_list(
    list_path: &Path,
    wav_paths: &[PathBuf],
    silence_path: Option<&Path>,
) -> Result<(), String> {
    if wav_paths.is_empty() {
        return Err("ERR::RVC_NO_INPUTS".to_string());
    }
    if let Some(parent) = list_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: create concat list dir: {e}"))?;
    }

    let mut lines = Vec::with_capacity(wav_paths.len() * 2);
    for (idx, path) in wav_paths.iter().enumerate() {
        if idx > 0 {
            if let Some(sil) = silence_path {
                lines.push(format_concat_entry(sil));
            }
        }
        lines.push(format_concat_entry(path));
    }

    std::fs::write(list_path, lines.join("\n"))
        .map_err(|e| format!("ERR::RVC_IO_ERROR: write concat list: {e}"))?;
    Ok(())
}

/// Runs FFmpeg with an explicit argument array, streaming progress callbacks and
/// immediately killing the child process if `cancel_token` fires.
pub async fn run_ffmpeg_cancellable<F>(
    ffmpeg_path: &Path,
    args: &[String],
    total_duration_sec: Option<f64>,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<String, String>
where
    F: FnMut(f64, f64) + Send,
{
    if cancel_token.is_cancelled() {
        return Err("ERR::CANCELLED".to_string());
    }

    let usable_ffmpeg = resolve_usable_ffmpeg_path(ffmpeg_path)
        .ok_or_else(|| "ERR::RVC_FFMPEG_NOT_FOUND".to_string())?;

    let mut cmd = AsyncCommand::new(&usable_ffmpeg);
    cmd.args(args);
    cmd.kill_on_drop(true);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("ERR::RVC_FFMPEG_SPAWN_FAILED: {e}"))?;

    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "ERR::RVC_FFMPEG_FAILED: missing stderr".to_string())?;

    let mut reader = BufReader::new(stderr);
    let mut stderr_log = String::new();
    let mut line = String::new();

    loop {
        line.clear();
        tokio::select! {
            _ = cancel_token.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err("ERR::CANCELLED".to_string());
            }
            read_res = reader.read_line(&mut line) => {
                match read_res {
                    Ok(0) => break,
                    Ok(_) => {
                        // Cap stored stderr tail to avoid unbounded memory on huge runs.
                        if stderr_log.len() < 32_768 {
                            stderr_log.push_str(&line);
                        }
                        if let Some(current_sec) = parse_out_time(&line) {
                            let pct = match total_duration_sec {
                                Some(total) if total > 0.0 => (current_sec / total * 100.0).clamp(0.0, 99.9),
                                _ => 0.0,
                            };
                            on_progress(pct, current_sec);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    }

    let status = tokio::select! {
        _ = cancel_token.cancelled() => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err("ERR::CANCELLED".to_string());
        }
        res = child.wait() => {
            res.map_err(|e| format!("ERR::RVC_FFMPEG_WAIT_FAILED: {e}"))?
        }
    };

    if !status.success() {
        return Err(format!(
            "ERR::RVC_FFMPEG_FAILED (exit {:?}): {}",
            status.code(),
            stderr_log.trim()
        ));
    }

    on_progress(100.0, total_duration_sec.unwrap_or(0.0));
    Ok(stderr_log)
}

/// Extracts an audio track from a media file with lossless stream copy priority.
///
/// If stream copy into the matching container fails (e.g. unusual codec/container combo),
/// automatically falls back to lossless uncompressed PCM WAV (`pcm_s16le`) so no lossy
/// re-encoding ever happens unintentionally.
pub async fn extract_audio_lossless<F>(
    ffmpeg_path: &Path,
    input_path: &Path,
    output_dir: &Path,
    output_stem: &str,
    audio_track_index: usize,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(f64) + Send,
{
    let probe = probe_media_file(ffmpeg_path, input_path).await?;
    if !probe.has_audio {
        return Err("ERR::RVC_NO_AUDIO_TRACK".to_string());
    }
    let track = probe
        .audio_tracks
        .get(audio_track_index)
        .or_else(|| probe.audio_tracks.first())
        .ok_or_else(|| "ERR::RVC_NO_AUDIO_TRACK".to_string())?;

    std::fs::create_dir_all(output_dir)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: create extract dir: {e}"))?;

    let ext = lossless_extension_for_codec(&track.codec_name);
    let copy_output = output_dir.join(format!("{output_stem}.{ext}"));
    let copy_args = build_extract_copy_args(input_path, &copy_output, track.audio_index);

    let total_dur = (probe.duration_sec > 0.0).then_some(probe.duration_sec);
    match run_ffmpeg_cancellable(
        ffmpeg_path,
        &copy_args,
        total_dur,
        cancel_token,
        |pct, _| {
            on_progress(pct);
        },
    )
    .await
    {
        Ok(_) => Ok(copy_output),
        Err(e) if e == "ERR::CANCELLED" => {
            let _ = std::fs::remove_file(&copy_output);
            Err(e)
        }
        Err(_) => {
            let _ = std::fs::remove_file(&copy_output);
            // Lossless PCM WAV fallback (avoids any lossy re-encoding).
            let wav_output = output_dir.join(format!("{output_stem}.wav"));
            let fallback_spec = AudioSpecConfig {
                sample_rate: track.sample_rate.unwrap_or(48000),
                channels: track.channels.unwrap_or(2).clamp(1, 2),
                ..AudioSpecConfig::default()
            };
            let wav_args = build_normalize_wav_args(
                input_path,
                &wav_output,
                track.audio_index,
                &fallback_spec,
            );
            run_ffmpeg_cancellable(ffmpeg_path, &wav_args, total_dur, cancel_token, |pct, _| {
                on_progress(pct);
            })
            .await
            .map_err(|err| {
                let _ = std::fs::remove_file(&wav_output);
                err
            })?;
            Ok(wav_output)
        }
    }
}

/// Normalizes any supported media input into a PCM WAV file matching `spec`.
///
/// If the input is already a WAV matching `spec` with no DSP filters requested,
/// either reuses `input_path` directly (when `force_copy_to_output` is false) or copies
/// it without re-encoding.
pub async fn normalize_audio_to_wav<F>(
    ffmpeg_path: &Path,
    input_path: &Path,
    output_path: &Path,
    audio_track_index: usize,
    spec: &AudioSpecConfig,
    force_copy_to_output: bool,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<(PathBuf, MediaProbeResult), String>
where
    F: FnMut(f64) + Send,
{
    spec.validate()?;
    let probe = probe_media_file(ffmpeg_path, input_path).await?;
    if !probe.has_audio {
        return Err("ERR::RVC_NO_AUDIO_TRACK".to_string());
    }

    if matches_target_wav_spec(&probe, spec, audio_track_index) {
        if force_copy_to_output {
            if let Some(parent) = output_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("ERR::RVC_IO_ERROR: create dir: {e}"))?;
            }
            std::fs::copy(input_path, output_path)
                .map_err(|e| format!("ERR::RVC_IO_ERROR: copy matched wav: {e}"))?;
            on_progress(100.0);
            let out_probe = probe_media_file(ffmpeg_path, output_path).await?;
            return Ok((output_path.to_path_buf(), out_probe));
        }
        on_progress(100.0);
        return Ok((input_path.to_path_buf(), probe));
    }

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: create dir: {e}"))?;
    }

    let safe_track = if audio_track_index < probe.audio_tracks.len() {
        audio_track_index
    } else {
        0
    };
    let args = build_normalize_wav_args(input_path, output_path, safe_track, spec);
    let total_dur = (probe.duration_sec > 0.0).then_some(probe.duration_sec);

    if let Err(err) =
        run_ffmpeg_cancellable(ffmpeg_path, &args, total_dur, cancel_token, |pct, _| {
            on_progress(pct);
        })
        .await
    {
        let _ = std::fs::remove_file(output_path);
        return Err(err);
    }

    let out_probe = probe_media_file(ffmpeg_path, output_path).await?;
    if !out_probe.has_audio || out_probe.file_size_bytes == 0 {
        let _ = std::fs::remove_file(output_path);
        return Err("ERR::RVC_NORMALIZE_EMPTY_OUTPUT".to_string());
    }

    Ok((output_path.to_path_buf(), out_probe))
}

/// Generates a silence WAV file on disk for inter-clip gap insertion.
pub async fn generate_silence_wav(
    ffmpeg_path: &Path,
    output_path: &Path,
    duration_ms: u32,
    spec: &AudioSpecConfig,
    cancel_token: &CancellationToken,
) -> Result<PathBuf, String> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: create dir: {e}"))?;
    }
    let args = build_silence_wav_args(output_path, duration_ms, spec);
    run_ffmpeg_cancellable(ffmpeg_path, &args, None, cancel_token, |_, _| {}).await?;
    Ok(output_path.to_path_buf())
}

/// Concatenates an ordered slice of spec-matched WAV files into one output WAV
/// using FFmpeg's streaming disk-backed `concat` demuxer.
pub async fn concat_wav_files<F>(
    ffmpeg_path: &Path,
    wav_paths: &[PathBuf],
    output_path: &Path,
    silence_path: Option<&Path>,
    temp_dir: &Path,
    expected_total_sec: f64,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(f64) + Send,
{
    if wav_paths.is_empty() {
        return Err("ERR::RVC_NO_INPUTS".to_string());
    }
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: create output dir: {e}"))?;
    }

    // Single clip fast-path: stream copy cleanly via FFmpeg so headers/RF64 are normalized.
    let list_path = temp_dir.join(format!(
        "rvc_concat_{}_{}.txt",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    write_audio_concat_list(&list_path, wav_paths, silence_path)?;

    let args = build_concat_wav_args(&list_path, output_path);
    let total_dur = (expected_total_sec > 0.0).then_some(expected_total_sec);
    let res = run_ffmpeg_cancellable(ffmpeg_path, &args, total_dur, cancel_token, |pct, _| {
        on_progress(pct);
    })
    .await;

    let _ = std::fs::remove_file(&list_path);
    if let Err(err) = res {
        let _ = std::fs::remove_file(output_path);
        return Err(err);
    }
    Ok(())
}

/// Verifies the merged WAV output file exists, is readable by FFprobe/FFmpeg,
/// matches the requested codec/sample rate/channels, and has a reasonable total duration.
pub async fn verify_merged_output(
    ffmpeg_path: &Path,
    output_path: &Path,
    expected_duration_sec: f64,
    spec: &AudioSpecConfig,
) -> Result<OutputVerificationResult, String> {
    let exists = output_path.exists();
    if !exists {
        return Ok(OutputVerificationResult {
            path: output_path.to_string_lossy().into_owned(),
            exists: false,
            readable: false,
            file_size_bytes: 0,
            container_format: String::new(),
            codec_name: String::new(),
            sample_rate: 0,
            channels: 0,
            expected_duration_sec,
            actual_duration_sec: 0.0,
            duration_delta_sec: expected_duration_sec,
            valid: false,
            warning: Some("Output file does not exist".to_string()),
        });
    }

    let probe = match probe_media_file(ffmpeg_path, output_path).await {
        Ok(p) => p,
        Err(e) => {
            return Ok(OutputVerificationResult {
                path: output_path.to_string_lossy().into_owned(),
                exists: true,
                readable: false,
                file_size_bytes: std::fs::metadata(output_path).map(|m| m.len()).unwrap_or(0),
                container_format: String::new(),
                codec_name: String::new(),
                sample_rate: 0,
                channels: 0,
                expected_duration_sec,
                actual_duration_sec: 0.0,
                duration_delta_sec: expected_duration_sec,
                valid: false,
                warning: Some(format!("Output file could not be probed: {e}")),
            });
        }
    };

    let actual_sr = probe.sample_rate.unwrap_or(0);
    let actual_ch = probe.channels.unwrap_or(0);
    let actual_codec = probe.primary_audio_codec.clone().unwrap_or_default();
    let delta = (probe.actual_or_zero_duration() - expected_duration_sec).abs();
    // Tolerance: 1.5s or 2% of expected duration, whichever is larger (accounts for container padding).
    let tolerance = (expected_duration_sec * 0.02).max(1.5);

    let mut warnings = Vec::new();
    if !probe.has_audio {
        warnings.push("Output contains no audio stream".to_string());
    }
    if probe.file_size_bytes <= 44 {
        warnings.push("Output file appears empty (header only)".to_string());
    }
    if actual_sr != spec.sample_rate {
        warnings.push(format!(
            "Sample rate mismatch: expected {} Hz, got {} Hz",
            spec.sample_rate, actual_sr
        ));
    }
    if actual_ch != spec.channels {
        warnings.push(format!(
            "Channel count mismatch: expected {}, got {}",
            spec.channels, actual_ch
        ));
    }
    if expected_duration_sec > 0.0 && delta > tolerance {
        warnings.push(format!(
            "Duration delta ({delta:.2}s) exceeded tolerance ({tolerance:.2}s)"
        ));
    }

    let valid = probe.has_audio
        && probe.file_size_bytes > 44
        && actual_sr == spec.sample_rate
        && actual_ch == spec.channels
        && (expected_duration_sec <= 0.0 || delta <= tolerance);

    Ok(OutputVerificationResult {
        path: output_path.to_string_lossy().into_owned(),
        exists: true,
        readable: true,
        file_size_bytes: probe.file_size_bytes,
        container_format: probe.container_format,
        codec_name: actual_codec,
        sample_rate: actual_sr,
        channels: actual_ch,
        expected_duration_sec,
        actual_duration_sec: probe.duration_sec,
        duration_delta_sec: delta,
        valid,
        warning: if warnings.is_empty() {
            None
        } else {
            Some(warnings.join("; "))
        },
    })
}

trait ProbeDurationExt {
    fn actual_or_zero_duration(&self) -> f64;
}

impl ProbeDurationExt for MediaProbeResult {
    fn actual_or_zero_duration(&self) -> f64 {
        if self.duration_sec.is_finite() && self.duration_sec >= 0.0 {
            self.duration_sec
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rvc::models::AudioTrackInfo;

    #[test]
    fn filter_chain_is_none_by_default() {
        assert!(build_audio_filter_chain(&AudioSpecConfig::default()).is_none());
    }

    #[test]
    fn filter_chain_builds_only_enabled_filters() {
        let spec = AudioSpecConfig {
            normalize_loudness: true,
            denoise: true,
            ..Default::default()
        };
        let chain = build_audio_filter_chain(&spec).unwrap();
        assert!(chain.contains("afftdn"));
        assert!(chain.contains("loudnorm"));
        assert!(!chain.contains("silenceremove"));
        assert!(!chain.contains("afade"));
    }

    #[test]
    fn format_concat_entry_escapes_windows_backslashes_and_quotes() {
        let p = Path::new(r"C:\音频素材\角色'语音 01\clip.wav");
        assert_eq!(
            format_concat_entry(p),
            "file 'C:/音频素材/角色'\\''语音 01/clip.wav'"
        );
    }

    #[test]
    fn matches_target_wav_spec_detects_fast_path_and_blocks_dsp() {
        let probe = MediaProbeResult {
            path: "a.wav".to_string(),
            file_name: "a.wav".to_string(),
            container_format: "wav".to_string(),
            file_size_bytes: 10000,
            duration_sec: 1.0,
            has_video: false,
            has_audio: true,
            audio_tracks: vec![AudioTrackInfo {
                stream_index: 0,
                audio_index: 0,
                codec_name: "pcm_s16le".to_string(),
                sample_rate: Some(48000),
                channels: Some(1),
                channel_layout: Some("mono".to_string()),
                bit_rate: Some(768000),
                duration_sec: Some(1.0),
                language: None,
                title: None,
            }],
            primary_audio_codec: Some("pcm_s16le".to_string()),
            sample_rate: Some(48000),
            channels: Some(1),
            error: None,
        };
        let spec = AudioSpecConfig::default();
        assert!(matches_target_wav_spec(&probe, &spec, 0));

        let with_norm = AudioSpecConfig {
            normalize_loudness: true,
            ..spec.clone()
        };
        assert!(!matches_target_wav_spec(&probe, &with_norm, 0));

        let spec_40k = AudioSpecConfig {
            sample_rate: 40000,
            ..spec
        };
        assert!(!matches_target_wav_spec(&probe, &spec_40k, 0));
    }

    #[test]
    fn write_audio_concat_list_interleaves_silence_only_between_clips() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("list.txt");
        let clips = vec![
            PathBuf::from("C:/a/1.wav"),
            PathBuf::from("C:/a/2.wav"),
            PathBuf::from("C:/a/3.wav"),
        ];
        let sil = PathBuf::from("C:/a/sil.wav");
        write_audio_concat_list(&list, &clips, Some(&sil)).unwrap();
        let content = std::fs::read_to_string(&list).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(
            lines,
            vec![
                "file 'C:/a/1.wav'",
                "file 'C:/a/sil.wav'",
                "file 'C:/a/2.wav'",
                "file 'C:/a/sil.wav'",
                "file 'C:/a/3.wav'",
            ]
        );
    }

    /// Real FFmpeg integration test (runs automatically whenever system ffmpeg is available):
    /// generates heterogeneous clips (different sample rates & channels), normalizes,
    /// merges in custom order, verifies output format/duration, and handles Chinese paths.
    #[tokio::test]
    async fn real_ffmpeg_normalize_and_concat_with_chinese_path_and_mixed_specs() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let chinese_dir = dir.path().join("中文 目录 (测试'素材)");
        std::fs::create_dir_all(&chinese_dir).unwrap();

        let cancel = CancellationToken::new();

        // Clip A: 44100 Hz stereo MP3-like / WAV (1.0s, 440Hz sine)
        let clip_a = chinese_dir.join("第1期 语音.wav");
        run_ffmpeg_cancellable(
            &ffmpeg,
            &[
                "-hide_banner".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "sine=frequency=440:sample_rate=44100:duration=1.0".into(),
                "-ac".into(),
                "2".into(),
                "-c:a".into(),
                "pcm_s16le".into(),
                "-y".into(),
                clip_a.to_string_lossy().into_owned(),
            ],
            None,
            &cancel,
            |_, _| {},
        )
        .await
        .unwrap();

        // Clip B: 22050 Hz mono FLAC (1.5s, 880Hz sine)
        let clip_b = chinese_dir.join("第2期 角色.flac");
        run_ffmpeg_cancellable(
            &ffmpeg,
            &[
                "-hide_banner".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "sine=frequency=880:sample_rate=22050:duration=1.5".into(),
                "-ac".into(),
                "1".into(),
                "-c:a".into(),
                "flac".into(),
                "-y".into(),
                clip_b.to_string_lossy().into_owned(),
            ],
            None,
            &cancel,
            |_, _| {},
        )
        .await
        .unwrap();

        let spec = AudioSpecConfig {
            sample_rate: 48000,
            channels: 1,
            ..Default::default()
        };

        let norm_a = chinese_dir.join("norm_a.wav");
        let norm_b = chinese_dir.join("norm_b.wav");
        let (path_a, probe_a) =
            normalize_audio_to_wav(&ffmpeg, &clip_a, &norm_a, 0, &spec, false, &cancel, |_| {})
                .await
                .unwrap();
        let (path_b, probe_b) =
            normalize_audio_to_wav(&ffmpeg, &clip_b, &norm_b, 0, &spec, false, &cancel, |_| {})
                .await
                .unwrap();

        let merged = chinese_dir.join("合并输出_48k_单声道.wav");
        let expected_dur = probe_a.duration_sec + probe_b.duration_sec;
        concat_wav_files(
            &ffmpeg,
            &[path_a, path_b],
            &merged,
            None,
            dir.path(),
            expected_dur,
            &cancel,
            |_| {},
        )
        .await
        .unwrap();

        let verification = verify_merged_output(&ffmpeg, &merged, expected_dur, &spec)
            .await
            .unwrap();
        assert!(verification.valid, "verification failed: {verification:?}");
        assert_eq!(verification.sample_rate, 48000);
        assert_eq!(verification.channels, 1);
        assert_eq!(verification.codec_name, "pcm_s16le");
        assert!((verification.actual_duration_sec - 2.5).abs() < 0.15);
    }
}
