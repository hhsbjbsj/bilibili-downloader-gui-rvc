//! Data transfer objects and configuration models for the RVC Audio Material Workbench.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Supported local video file extensions used when scanning folders.
pub const SUPPORTED_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "avi", "mov", "flv", "webm"];

/// Supported local audio file extensions used when scanning folders.
pub const SUPPORTED_AUDIO_EXTENSIONS: &[&str] =
    &["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus"];

/// Single audio stream discovered inside a media file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackInfo {
    /// Absolute FFmpeg stream index (e.g. 1 in `0:1`).
    pub stream_index: usize,
    /// Relative audio stream index (`0:a:{audio_index}`).
    pub audio_index: usize,
    /// Codec name reported by FFprobe/FFmpeg (e.g. "aac", "pcm_s16le", "flac").
    pub codec_name: String,
    /// Sample rate in Hz (e.g. 48000, 44100).
    pub sample_rate: Option<u32>,
    /// Number of audio channels (1 = mono, 2 = stereo, etc.).
    pub channels: Option<u16>,
    /// Human-readable channel layout (e.g. "mono", "stereo").
    pub channel_layout: Option<String>,
    /// Bitrate in bits per second, if known.
    pub bit_rate: Option<u64>,
    /// Stream duration in seconds, if known.
    pub duration_sec: Option<f64>,
    /// Optional language tag (e.g. "chi", "jpn", "und").
    pub language: Option<String>,
    /// Optional track title metadata.
    pub title: Option<String>,
}

/// Complete media probe result obtained via FFprobe (or FFmpeg header fallback).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaProbeResult {
    /// Absolute filesystem path that was probed.
    pub path: String,
    /// File name component.
    pub file_name: String,
    /// Actual container/format detected from file headers (never guessed from extension).
    pub container_format: String,
    /// File size in bytes.
    pub file_size_bytes: u64,
    /// Total media duration in seconds.
    pub duration_sec: f64,
    /// Whether at least one video stream is present.
    pub has_video: bool,
    /// Whether at least one audio stream is present.
    pub has_audio: bool,
    /// All audio tracks found in the file.
    pub audio_tracks: Vec<AudioTrackInfo>,
    /// Primary audio codec (from track 0 if present).
    pub primary_audio_codec: Option<String>,
    /// Primary audio sample rate in Hz.
    pub sample_rate: Option<u32>,
    /// Primary audio channel count.
    pub channels: Option<u16>,
    /// Optional probe warning or error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Classification of a parsed Bilibili source item.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BiliSourceKind {
    Video,
    MultiPart,
    Collection,
    Series,
    UpSpace,
    Bangumi,
}

/// A single resolved Bilibili video / part entry ready for selection & queueing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BiliSourceItem {
    /// Deduplication key (`{bvid}:{cid}` or `ep:{ep_id}:{cid}`).
    pub key: String,
    /// Canonical BV id.
    pub bvid: String,
    /// Content ID (part cid). May be 0 until resolved when listed from space/collection.
    pub cid: i64,
    /// Optional bangumi episode ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ep_id: Option<i64>,
    /// 1-based part number within the video.
    pub page: i32,
    /// Total parts in the parent video.
    pub total_pages: i32,
    /// Video title.
    pub title: String,
    /// Specific part title (for multi-P videos).
    pub part_title: String,
    /// Display title combining video & part title cleanly.
    pub display_title: String,
    /// Cover image URL.
    pub cover_url: String,
    /// Duration in seconds.
    pub duration_sec: f64,
    /// Source category.
    pub source_kind: BiliSourceKind,
    /// Parent collection / series / uploader label if applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_title: Option<String>,
    /// Uploader name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Original ordering index from Bilibili.
    pub original_index: usize,
    /// Canonical web URL for reference & manifest export.
    pub canonical_url: String,
}

/// Error reported while parsing one line/URL in a batch import.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BiliParseError {
    pub input: String,
    pub message: String,
}

/// Result of parsing one or more Bilibili links / IDs / playlists / UP spaces.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BiliBatchParseResult {
    pub items: Vec<BiliSourceItem>,
    pub skipped_duplicates: usize,
    pub errors: Vec<BiliParseError>,
}

/// Target RVC audio format standardization parameters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioSpecConfig {
    /// Output container format (default: "wav").
    #[serde(default = "default_output_format")]
    pub output_format: String,
    /// FFmpeg audio codec (default: "pcm_s16le").
    #[serde(default = "default_sample_fmt")]
    pub sample_fmt: String,
    /// Target sample rate in Hz (default: 48000).
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    /// Target channel count: 1 (Mono, default) or 2 (Stereo).
    #[serde(default = "default_channels")]
    pub channels: u16,
    /// Optional loudness normalization (default: false — never alter voice dynamics by default).
    #[serde(default)]
    pub normalize_loudness: bool,
    /// Optional gentle spectral denoising (default: false).
    #[serde(default)]
    pub denoise: bool,
    /// Optional silence trimming (default: false).
    #[serde(default)]
    pub remove_silence: bool,
    /// Optional short fade in/out per clip (default: false).
    #[serde(default)]
    pub fade_in_out: bool,
    /// Fade duration in milliseconds when `fade_in_out` is enabled.
    #[serde(default = "default_fade_ms")]
    pub fade_duration_ms: u32,
    /// Silence inserted between consecutive clips during merge, in milliseconds (default: 0).
    #[serde(default)]
    pub inter_clip_silence_ms: u32,
}

fn default_output_format() -> String {
    "wav".to_string()
}

fn default_sample_fmt() -> String {
    "pcm_s16le".to_string()
}

fn default_sample_rate() -> u32 {
    48000
}

fn default_channels() -> u16 {
    1
}

fn default_fade_ms() -> u32 {
    50
}

impl Default for AudioSpecConfig {
    fn default() -> Self {
        Self {
            output_format: default_output_format(),
            sample_fmt: default_sample_fmt(),
            sample_rate: default_sample_rate(),
            channels: default_channels(),
            normalize_loudness: false,
            denoise: false,
            remove_silence: false,
            fade_in_out: false,
            fade_duration_ms: default_fade_ms(),
            inter_clip_silence_ms: 0,
        }
    }
}

impl AudioSpecConfig {
    /// Validates user-supplied audio specification parameters.
    pub fn validate(&self) -> Result<(), String> {
        if !(8000..=192_000).contains(&self.sample_rate) {
            return Err("ERR::RVC_INVALID_SAMPLE_RATE".to_string());
        }
        if self.channels != 1 && self.channels != 2 {
            return Err("ERR::RVC_INVALID_CHANNELS".to_string());
        }
        if self.inter_clip_silence_ms > 60_000 {
            return Err("ERR::RVC_INVALID_SILENCE_MS".to_string());
        }
        match self.sample_fmt.as_str() {
            "pcm_s16le" | "pcm_s24le" | "pcm_f32le" => {}
            _ => return Err("ERR::RVC_INVALID_CODEC".to_string()),
        }
        Ok(())
    }

    /// Returns bytes per second for uncompressed PCM WAV output.
    pub fn bytes_per_second(&self) -> u64 {
        let bytes_per_sample: u64 = match self.sample_fmt.as_str() {
            "pcm_s24le" => 3,
            "pcm_f32le" => 4,
            _ => 2,
        };
        u64::from(self.sample_rate) * u64::from(self.channels) * bytes_per_sample
    }

    /// Returns whether any destructive/modifying DSP filter is enabled.
    pub fn has_dsp_filters(&self) -> bool {
        self.normalize_loudness || self.denoise || self.remove_silence || self.fade_in_out
    }
}

/// Processing mode for the RVC Audio Material Workbench.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RvcProcessMode {
    /// Mode 1: Download standalone audio tracks from Bilibili only.
    DownloadAudioOnly,
    /// Mode 2: Batch extract audio tracks from local videos (lossless priority).
    ExtractLocalAudio,
    /// Mode 3: Normalize & concatenate local + already-downloaded materials into one WAV.
    MergeExisting,
    /// Mode 4 (default): One-click download, extract, normalize, and merge into one WAV.
    #[default]
    OneClickFull,
}

/// Export format for the merge timeline manifest.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ManifestFormat {
    #[default]
    None,
    Json,
    Csv,
    Both,
}

/// Retention and intermediate file handling options.
///
/// Safety invariant: user-imported local source files are NEVER deleted
/// regardless of retention flags.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPolicy {
    /// Keep original downloaded Bilibili audio files in output/raw folder.
    #[serde(default = "default_true")]
    pub keep_original_downloads: bool,
    /// Keep individually normalized WAV files for each item.
    #[serde(default)]
    pub keep_normalized_wavs: bool,
    /// Keep only the final merged WAV (deletes downloaded raw & normalized temp files,
    /// NEVER deletes user-imported local files).
    #[serde(default)]
    pub keep_only_merged: bool,
    /// Optional manifest export format (JSON / CSV / Both).
    #[serde(default)]
    pub export_manifest: ManifestFormat,
}

fn default_true() -> bool {
    true
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            keep_original_downloads: true,
            keep_normalized_wavs: false,
            keep_only_merged: false,
            export_manifest: ManifestFormat::Json,
        }
    }
}

/// Origin type of a queue item in the workbench.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MaterialSourceType {
    Bilibili,
    LocalVideo,
    LocalAudio,
}

/// Lifecycle state of an individual item in the workbench queue.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MaterialStatus {
    #[default]
    Pending,
    Parsing,
    Downloading,
    Converting,
    Merging,
    Completed,
    Failed,
    Cancelled,
}

/// Policy for handling failed items right before the merge step.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum FailedItemPolicy {
    /// Pause before merge and ask the user explicitly (default — never silently omit).
    #[default]
    AskBeforeMerge,
    /// User explicitly confirmed skipping failed items and merging successful ones.
    SkipFailed,
}

/// Single material entry passed into the pipeline or persisted in session snapshots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchItem {
    pub id: String,
    pub title: String,
    pub source_type: MaterialSourceType,
    /// Display string for source (e.g. "B站 BV1xxx P1", "本地视频", "本地音频").
    pub source_label: String,
    /// Local file path (for local files, or once downloaded from Bilibili).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    /// Bilibili BV id (if Bilibili source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bvid: Option<String>,
    /// Bilibili part cid (if Bilibili source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cid: Option<i64>,
    /// Optional bangumi ep_id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ep_id: Option<i64>,
    /// Part number (1-indexed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<i32>,
    /// Canonical source URL (for Bilibili sources).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// Cover thumbnail URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Original order index when imported.
    pub original_index: usize,
    /// Whether this item is selected for processing.
    #[serde(default = "default_true")]
    pub selected: bool,
    /// Detected duration in seconds.
    #[serde(default)]
    pub duration_sec: f64,
    /// Detected container/codec format.
    #[serde(default)]
    pub format: String,
    /// Detected sample rate in Hz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// Detected audio channels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    /// Available audio tracks probed by FFprobe.
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrackInfo>,
    /// Selected relative audio track index (`0:a:{selected_audio_track}`).
    #[serde(default)]
    pub selected_audio_track: usize,
    /// Whether the file has any audio track (false triggers explicit warning).
    #[serde(default = "default_true")]
    pub has_audio: bool,
    /// Current item status.
    #[serde(default)]
    pub status: MaterialStatus,
    /// Download/process progress (0.0 ..= 100.0).
    #[serde(default)]
    pub progress: f64,
    /// Detailed error message if failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Cached normalized WAV path from the current or previous run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_path: Option<String>,
    /// Extracted audio path (Mode 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extracted_path: Option<String>,
}

/// Request payload to start an RVC Workbench pipeline run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchRunRequest {
    pub run_id: String,
    pub mode: RvcProcessMode,
    pub items: Vec<WorkbenchItem>,
    pub audio_spec: AudioSpecConfig,
    pub retention: RetentionPolicy,
    /// Directory where final output, optional raw/normalized folders, and manifests are written.
    pub output_dir: String,
    /// Base filename (with or without `.wav`) for the merged audio file.
    pub output_filename: String,
    /// Max concurrent Bilibili downloads (clamped to 1..=8).
    #[serde(default = "default_download_concurrency")]
    pub download_concurrency: usize,
    /// Max concurrent FFmpeg extraction/conversion jobs (clamped to 1..=6).
    #[serde(default = "default_convert_concurrency")]
    pub convert_concurrency: usize,
    /// How to proceed if one or more items fail before the merge stage.
    #[serde(default)]
    pub failed_item_policy: FailedItemPolicy,
}

fn default_download_concurrency() -> usize {
    3
}

fn default_convert_concurrency() -> usize {
    2
}

/// Verification report for the merged WAV file produced by the pipeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OutputVerificationResult {
    pub path: String,
    pub exists: bool,
    pub readable: bool,
    pub file_size_bytes: u64,
    pub container_format: String,
    pub codec_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub expected_duration_sec: f64,
    pub actual_duration_sec: f64,
    pub duration_delta_sec: f64,
    pub valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Single clip record in the exported merge manifest (JSON / CSV).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub order: usize,
    pub id: String,
    pub title: String,
    pub source_type: MaterialSourceType,
    pub source_ref: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub start_timecode: String,
    pub end_timecode: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub original_format: String,
}

/// Summary of a failed item returned for pre-merge user confirmation or final reporting.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FailedItemSummary {
    pub id: String,
    pub title: String,
    pub stage: String,
    pub error: String,
}

/// Outcome of a pipeline run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchRunResult {
    pub run_id: String,
    /// `"completed"`, `"awaiting_merge_decision"`, `"cancelled"`, or `"failed"`.
    pub status: String,
    pub total_items: usize,
    pub succeeded_items: usize,
    pub failed_items: Vec<FailedItemSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<OutputVerificationResult>,
    #[serde(default)]
    pub exported_files: Vec<String>,
    #[serde(default)]
    pub manifest_paths: Vec<String>,
    #[serde(default)]
    pub manifest_entries: Vec<ManifestEntry>,
    /// Prepared normalized paths keyed by item ID (returned when pausing for merge decision).
    #[serde(default)]
    pub prepared_items: Vec<WorkbenchItem>,
}

/// Disk space report for the chosen output directory.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceInfo {
    pub path: String,
    pub available_bytes: u64,
    pub estimated_required_bytes: u64,
    pub estimated_wav_bytes: u64,
    pub sufficient: bool,
    pub exceeds_standard_wav_4gb: bool,
}

/// Persisted snapshot of the RVC workbench state for crash / abnormal-exit recovery.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSessionSnapshot {
    pub items: Vec<WorkbenchItem>,
    pub mode: RvcProcessMode,
    pub audio_spec: AudioSpecConfig,
    pub retention: RetentionPolicy,
    pub output_dir: String,
    pub output_filename: String,
    pub download_concurrency: usize,
    pub convert_concurrency: usize,
    /// True if a run was actively in progress when this snapshot was saved.
    pub was_running: bool,
    pub updated_at: String,
}

/// Real-time progress event emitted over Tauri events (`rvc://item-update`, `rvc://run-progress`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemUpdateEvent {
    pub run_id: String,
    pub item_id: String,
    pub status: MaterialStatus,
    pub progress: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extracted_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Overall pipeline progress event (`rvc://run-progress`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunProgressEvent {
    pub run_id: String,
    pub stage: String,
    pub overall_progress: f64,
    pub completed_count: usize,
    pub total_count: usize,
    pub message: String,
}

/// Log entry emitted to the workbench log drawer (`rvc://log`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchLogEvent {
    pub run_id: String,
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

/// Compares two strings using natural numeric ordering so that
/// `"第1期"`, `"第2期"`, `"第3期"`, `"第10期"` sort in human order instead of lexicographic order.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    loop {
        match (a_chars.peek(), b_chars.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut a_digits = String::new();
                while let Some(&c) = a_chars.peek() {
                    if c.is_ascii_digit() {
                        a_digits.push(c);
                        a_chars.next();
                    } else {
                        break;
                    }
                }
                let mut b_digits = String::new();
                while let Some(&c) = b_chars.peek() {
                    if c.is_ascii_digit() {
                        b_digits.push(c);
                        b_chars.next();
                    } else {
                        break;
                    }
                }

                let a_trimmed = a_digits.trim_start_matches('0');
                let b_trimmed = b_digits.trim_start_matches('0');
                let num_ord = a_trimmed
                    .len()
                    .cmp(&b_trimmed.len())
                    .then_with(|| a_trimmed.cmp(b_trimmed));
                if num_ord != Ordering::Equal {
                    return num_ord;
                }
                // Tie-break equal numeric values by digit length ("01" < "1" -> fewer leading zeros later)
                let len_ord = a_digits.len().cmp(&b_digits.len());
                if len_ord != Ordering::Equal {
                    return len_ord;
                }
            }
            (Some(&ac), Some(&bc)) => {
                let ord = ac
                    .to_lowercase()
                    .cmp(bc.to_lowercase())
                    .then_with(|| ac.cmp(&bc));
                if ord != Ordering::Equal {
                    return ord;
                }
                a_chars.next();
                b_chars.next();
            }
        }
    }
}

/// Formats seconds into `HH:MM:SS.mmm` timecode for manifests and UI display.
pub fn format_timecode(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_sec = total_ms / 1000;
    let sec = total_sec % 60;
    let min = (total_sec / 60) % 60;
    let hour = total_sec / 3600;
    format!("{hour:02}:{min:02}:{sec:02}.{ms:03}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_orders_chinese_episode_numbers_correctly() {
        let mut names = vec!["第10期", "第2期", "第1期", "第3期", "第20期", "第11期"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["第1期", "第2期", "第3期", "第10期", "第11期", "第20期"]
        );
    }

    #[test]
    fn natural_sort_handles_mixed_ascii_and_zeros() {
        let mut names = vec!["ep10.wav", "ep2.wav", "ep1.wav", "ep01.wav", "ep100.wav"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["ep1.wav", "ep01.wav", "ep2.wav", "ep10.wav", "ep100.wav"]
        );
    }

    #[test]
    fn audio_spec_defaults_match_rvc_safe_defaults() {
        let spec = AudioSpecConfig::default();
        assert_eq!(spec.output_format, "wav");
        assert_eq!(spec.sample_fmt, "pcm_s16le");
        assert_eq!(spec.sample_rate, 48000);
        assert_eq!(spec.channels, 1);
        assert!(!spec.normalize_loudness);
        assert!(!spec.denoise);
        assert!(!spec.remove_silence);
        assert!(!spec.fade_in_out);
        assert_eq!(spec.inter_clip_silence_ms, 0);
        assert!(!spec.has_dsp_filters());
        assert_eq!(spec.bytes_per_second(), 96_000);
        assert!(spec.validate().is_ok());
    }

    #[test]
    fn audio_spec_validation_rejects_invalid_values() {
        let bad_sr = AudioSpecConfig {
            sample_rate: 100,
            ..Default::default()
        };
        assert_eq!(
            bad_sr.validate().unwrap_err(),
            "ERR::RVC_INVALID_SAMPLE_RATE"
        );

        let bad_ch = AudioSpecConfig {
            channels: 6,
            ..Default::default()
        };
        assert_eq!(bad_ch.validate().unwrap_err(), "ERR::RVC_INVALID_CHANNELS");
    }

    #[test]
    fn format_timecode_renders_hh_mm_ss_mmm() {
        assert_eq!(format_timecode(0.0), "00:00:00.000");
        assert_eq!(format_timecode(65.125), "00:01:05.125");
        assert_eq!(format_timecode(3661.5), "01:01:01.500");
    }
}
