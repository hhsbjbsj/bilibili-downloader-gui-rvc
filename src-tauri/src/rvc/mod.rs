//! RVC Audio Material Workbench backend module.
//!
//! Provides modular media probing, Bilibili batch import & standalone audio download,
//! FFmpeg lossless extraction, RVC audio spec normalization, streaming disk-backed WAV
//! concatenation, local audio preview streaming, and crash-safe session persistence.

pub mod audio_ops;
pub mod bilibili_batch;
pub mod models;
pub mod pipeline;
pub mod preview;
pub mod probe;
pub mod session_store;

use models::{
    AudioSpecConfig, BiliBatchParseResult, DiskSpaceInfo, MediaProbeResult, RvcProcessMode,
    WorkbenchRunRequest, WorkbenchRunResult, WorkbenchSessionSnapshot,
};
use preview::PreviewRegistry;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

/// Managed Tauri state for the RVC Audio Material Workbench.
#[derive(Debug, Default)]
pub struct RvcWorkbenchState {
    active_runs: Mutex<HashMap<String, CancellationToken>>,
    pub preview_registry: PreviewRegistry,
}

impl RvcWorkbenchState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_run(&self, run_id: &str) -> CancellationToken {
        let token = CancellationToken::new();
        let mut guard = self.active_runs.lock().unwrap();
        guard.insert(run_id.to_string(), token.clone());
        token
    }

    pub fn finish_run(&self, run_id: &str) {
        let mut guard = self.active_runs.lock().unwrap();
        guard.remove(run_id);
    }

    pub fn cancel_run(&self, run_id: Option<&str>) -> usize {
        let mut guard = self.active_runs.lock().unwrap();
        match run_id {
            Some(id) => {
                if let Some(tok) = guard.remove(id) {
                    tok.cancel();
                    1
                } else {
                    0
                }
            }
            None => {
                let count = guard.len();
                for tok in guard.values() {
                    tok.cancel();
                }
                guard.clear();
                count
            }
        }
    }
}

/// Probes one or more local media files concurrently via FFprobe (with FFmpeg fallback),
/// preserving the original input ordering.
#[tauri::command]
pub async fn rvc_probe_local_files(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<MediaProbeResult>, String> {
    use futures::stream::{self, StreamExt};

    let ffmpeg_path = crate::utils::paths::get_ffmpeg_path(&app);
    let indexed: Vec<(usize, String)> = paths.into_iter().enumerate().collect();
    let total = indexed.len();

    let mut probed: Vec<(usize, MediaProbeResult)> =
        stream::iter(indexed.into_iter().map(|(idx, raw)| {
            let ffmpeg_path = ffmpeg_path.clone();
            async move {
                let p = PathBuf::from(&raw);
                let info = match probe::probe_media_file(&ffmpeg_path, &p).await {
                    Ok(info) => info,
                    Err(err) => {
                        let file_name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| raw.clone());
                        MediaProbeResult {
                            path: raw,
                            file_name,
                            container_format: "unknown".to_string(),
                            file_size_bytes: std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0),
                            duration_sec: 0.0,
                            has_video: false,
                            has_audio: false,
                            audio_tracks: vec![],
                            primary_audio_codec: None,
                            sample_rate: None,
                            channels: None,
                            error: Some(err),
                        }
                    }
                };
                (idx, info)
            }
        }))
        .buffer_unordered(6)
        .collect()
        .await;

    probed.sort_by_key(|(idx, _)| *idx);
    let mut results = Vec::with_capacity(total);
    for (_, info) in probed {
        results.push(info);
    }
    Ok(results)
}

/// Returns a guaranteed usable default output directory for the RVC workbench
/// (`settings.dl_output_path` -> OS Downloads dir -> home dir).
#[tauri::command]
pub async fn rvc_default_output_dir(app: AppHandle) -> Result<String, String> {
    if let Ok(settings) = crate::handlers::settings::get_settings(&app).await {
        if let Some(dir) = settings.dl_output_path {
            if !dir.trim().is_empty() {
                return Ok(dir);
            }
        }
    }
    if let Ok(dl) = app.path().download_dir() {
        return Ok(dl.to_string_lossy().into_owned());
    }
    if let Ok(home) = app.path().home_dir() {
        return Ok(home.to_string_lossy().into_owned());
    }
    Ok(String::new())
}

/// Scans a local folder for supported video & audio files and probes each one.
#[tauri::command]
pub async fn rvc_scan_local_folder(
    app: AppHandle,
    folder_path: String,
    recursive: bool,
) -> Result<Vec<MediaProbeResult>, String> {
    let paths = probe::scan_local_folder(&PathBuf::from(&folder_path), recursive)?;
    let str_paths = paths
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    rvc_probe_local_files(app, str_paths).await
}

/// Parses one or more lines of Bilibili URLs / BV IDs / multi-P / collections / series / UP spaces.
#[tauri::command]
pub async fn rvc_parse_bilibili_batch(
    app: AppHandle,
    raw_input: String,
    expand_collection: Option<bool>,
    max_list_items: Option<usize>,
) -> Result<BiliBatchParseResult, String> {
    bilibili_batch::parse_bilibili_batch(
        &app,
        &raw_input,
        expand_collection.unwrap_or(false),
        max_list_items.unwrap_or(150),
    )
    .await
}

/// Executes an RVC Workbench processing run (Modes 1–4).
#[tauri::command]
pub async fn rvc_run_pipeline(
    app: AppHandle,
    request: WorkbenchRunRequest,
) -> Result<WorkbenchRunResult, String> {
    let state = app.state::<RvcWorkbenchState>();
    let run_id = request.run_id.clone();
    let cancel_token = state.register_run(&run_id);
    let result = pipeline::execute_workbench_pipeline(&app, request, cancel_token).await;
    state.finish_run(&run_id);
    result
}

/// Cancels an active RVC Workbench run (or all runs if `run_id` is omitted) and kills active FFmpeg processes.
#[tauri::command]
pub async fn rvc_cancel_pipeline(app: AppHandle, run_id: Option<String>) -> Result<usize, String> {
    let state = app.state::<RvcWorkbenchState>();
    Ok(state.cancel_run(run_id.as_deref()))
}

/// Checks available disk space and WAV 4GB threshold for the selected output directory.
#[tauri::command]
pub async fn rvc_check_disk_space(
    output_dir: String,
    total_duration_sec: f64,
    audio_spec: AudioSpecConfig,
    mode: RvcProcessMode,
    item_count: usize,
) -> Result<DiskSpaceInfo, String> {
    Ok(pipeline::check_disk_space(
        &output_dir,
        total_duration_sec,
        &audio_spec,
        mode,
        item_count,
    ))
}

/// Prepares a local audio/video file for in-app `<audio>` preview and returns an allowlisted
/// `rvc-audio://` playback URL.
#[tauri::command]
pub async fn rvc_prepare_audio_preview(
    app: AppHandle,
    file_path: String,
    audio_track_index: Option<usize>,
) -> Result<String, String> {
    let ffmpeg_path = crate::utils::paths::get_ffmpeg_path(&app);
    let preview_dir = app
        .path()
        .app_cache_dir()
        .or_else(|_| app.path().app_data_dir())
        .map(|d| d.join("rvc-preview-cache"))
        .unwrap_or_else(|_| std::env::temp_dir().join("rvc-preview-cache"));

    let playable = preview::prepare_preview_file(
        &ffmpeg_path,
        &PathBuf::from(&file_path),
        audio_track_index.unwrap_or(0),
        &preview_dir,
    )
    .await?;

    let state = app.state::<RvcWorkbenchState>();
    let token = state.preview_registry.register(playable);
    // On Windows WebView2, custom URI schemes resolve as `http://<scheme>.localhost/<path>`;
    // on macOS/Linux WKWebView/WebKitGTK, `<scheme>://localhost/<path>`.
    #[cfg(target_os = "windows")]
    let url = format!("http://rvc-audio.localhost/{token}");
    #[cfg(not(target_os = "windows"))]
    let url = format!("rvc-audio://localhost/{token}");
    Ok(url)
}

/// Saves the current workbench queue & settings snapshot for crash recovery.
#[tauri::command]
pub async fn rvc_save_session(
    app: AppHandle,
    snapshot: WorkbenchSessionSnapshot,
) -> Result<(), String> {
    let path = session_store::session_store_path(&app)?;
    session_store::save_snapshot_at(&path, &snapshot)
}

/// Loads the saved workbench session snapshot (resetting any crash-interrupted items).
#[tauri::command]
pub async fn rvc_load_session(app: AppHandle) -> Result<Option<WorkbenchSessionSnapshot>, String> {
    let path = session_store::session_store_path(&app)?;
    session_store::load_snapshot_at(&path)
}

/// Clears the saved workbench session snapshot.
#[tauri::command]
pub async fn rvc_clear_session(app: AppHandle) -> Result<(), String> {
    let path = session_store::session_store_path(&app)?;
    session_store::clear_snapshot_at(&path)
}
