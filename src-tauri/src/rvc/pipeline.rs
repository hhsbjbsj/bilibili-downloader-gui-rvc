//! End-to-end RVC Audio Material Workbench pipeline orchestrator.
//!
//! Coordinates independent concurrent download and FFmpeg conversion queues,
//! disk space verification, failure isolation with explicit pre-merge user confirmation,
//! streaming disk-backed WAV concatenation, post-merge verification, manifest export
//! (JSON / CSV), and retention cleanup (never deleting user-imported local files).

use super::audio_ops::{
    concat_wav_files, extract_audio_lossless, generate_silence_wav, normalize_audio_to_wav,
    verify_merged_output,
};
use super::bilibili_batch::download_bili_audio_track;
use super::models::{
    format_timecode, DiskSpaceInfo, FailedItemPolicy, FailedItemSummary, ItemUpdateEvent,
    ManifestEntry, ManifestFormat, MaterialSourceType, MaterialStatus, RetentionPolicy,
    RunProgressEvent, RvcProcessMode, WorkbenchItem, WorkbenchLogEvent, WorkbenchRunRequest,
    WorkbenchRunResult,
};
use super::probe::probe_media_file;
use crate::utils::paths::get_ffmpeg_path;
use crate::utils::sanitize::apply_title_replacements;
use futures::stream::{self, StreamExt};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// Standard RIFF WAV 4 GiB size threshold (minus small header margin).
const STANDARD_WAV_4GB_BYTES: u64 = 4_200_000_000;

/// Safety margin added to disk space estimates (50 MiB).
const DISK_SAFETY_MARGIN_BYTES: u64 = 50 * 1024 * 1024;

/// Estimates disk requirements and inspects available space on the target volume.
pub fn check_disk_space(
    output_dir: &str,
    total_duration_sec: f64,
    spec: &super::models::AudioSpecConfig,
    mode: RvcProcessMode,
    inter_clip_count: usize,
) -> DiskSpaceInfo {
    let dir_path = PathBuf::from(output_dir);
    let query_path = find_existing_ancestor(&dir_path);
    let available_bytes = fs2::available_space(&query_path).unwrap_or(u64::MAX);

    let silence_sec = if inter_clip_count > 1 && spec.inter_clip_silence_ms > 0 {
        ((inter_clip_count - 1) as f64) * (f64::from(spec.inter_clip_silence_ms) / 1000.0)
    } else {
        0.0
    };
    let effective_sec = (total_duration_sec.max(0.0) + silence_sec).max(0.0);
    let estimated_wav_bytes = (effective_sec * (spec.bytes_per_second() as f64)).ceil() as u64;

    // During OneClickFull / MergeExisting, temp normalized WAVs + final merged WAV coexist on disk.
    let estimated_required_bytes = match mode {
        RvcProcessMode::DownloadAudioOnly => {
            // Rough AAC 192kbps estimate (~24 KB/s) + buffer
            ((total_duration_sec.max(0.0) * 32_000.0) as u64) + DISK_SAFETY_MARGIN_BYTES
        }
        RvcProcessMode::ExtractLocalAudio => {
            ((total_duration_sec.max(0.0) * 64_000.0) as u64) + DISK_SAFETY_MARGIN_BYTES
        }
        RvcProcessMode::MergeExisting | RvcProcessMode::OneClickFull => {
            estimated_wav_bytes.saturating_mul(2) + DISK_SAFETY_MARGIN_BYTES
        }
    };

    DiskSpaceInfo {
        path: output_dir.to_string(),
        available_bytes,
        estimated_required_bytes,
        estimated_wav_bytes,
        sufficient: available_bytes >= estimated_required_bytes,
        exceeds_standard_wav_4gb: estimated_wav_bytes >= STANDARD_WAV_4GB_BYTES,
    }
}

fn find_existing_ancestor(path: &Path) -> PathBuf {
    let mut cur = path;
    while !cur.exists() {
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => return PathBuf::from("."),
        }
    }
    cur.to_path_buf()
}

fn emit_item_update<R: tauri::Runtime>(app: &AppHandle<R>, ev: ItemUpdateEvent) {
    let _ = app.emit("rvc://item-update", ev);
}

fn emit_run_progress<R: tauri::Runtime>(
    app: &AppHandle<R>,
    run_id: &str,
    stage: &str,
    overall_progress: f64,
    completed_count: usize,
    total_count: usize,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "rvc://run-progress",
        RunProgressEvent {
            run_id: run_id.to_string(),
            stage: stage.to_string(),
            overall_progress: overall_progress.clamp(0.0, 100.0),
            completed_count,
            total_count,
            message: message.into(),
        },
    );
}

fn emit_log<R: tauri::Runtime>(
    app: &AppHandle<R>,
    run_id: &str,
    level: &str,
    message: impl Into<String>,
) {
    let msg = message.into();
    match level {
        "error" => log::error!("[RVC][{}] {}", run_id, msg),
        "warn" => log::warn!("[RVC][{}] {}", run_id, msg),
        _ => log::info!("[RVC][{}] {}", run_id, msg),
    }
    let _ = app.emit(
        "rvc://log",
        WorkbenchLogEvent {
            run_id: run_id.to_string(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: msg,
        },
    );
}

fn safe_file_stem(name: &str, fallback_index: usize) -> String {
    let cleaned = apply_title_replacements(name, None)
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
        .trim()
        .to_string();
    let truncated: String = cleaned.chars().take(80).collect();
    if truncated.is_empty() {
        format!("item_{fallback_index:04}")
    } else {
        truncated
    }
}

fn resolve_merged_output_path(output_dir: &Path, output_filename: &str) -> PathBuf {
    let trimmed = output_filename.trim();
    let base = if trimmed.is_empty() {
        format!(
            "rvc_dataset_{}",
            chrono::Local::now().format("%Y%m%d_%H%M%S")
        )
    } else {
        trimmed.to_string()
    };
    let clean = apply_title_replacements(&base, None);
    if clean.to_ascii_lowercase().ends_with(".wav") {
        output_dir.join(clean)
    } else {
        output_dir.join(format!("{clean}.wav"))
    }
}

/// Runs the full RVC workbench pipeline for the selected items in `request`.
pub async fn execute_workbench_pipeline(
    app: &AppHandle,
    request: WorkbenchRunRequest,
    cancel_token: CancellationToken,
) -> Result<WorkbenchRunResult, String> {
    let ffmpeg_path = get_ffmpeg_path(app);
    execute_workbench_pipeline_with_ffmpeg(app, &ffmpeg_path, request, cancel_token).await
}

/// Path-injected core of [`execute_workbench_pipeline`] so integration tests can run
/// the entire 100-file / mixed-format / failure-gate / cancellation pipeline headlessly.
pub async fn execute_workbench_pipeline_with_ffmpeg<R: tauri::Runtime>(
    app: &AppHandle<R>,
    ffmpeg_path: &Path,
    request: WorkbenchRunRequest,
    cancel_token: CancellationToken,
) -> Result<WorkbenchRunResult, String> {
    request.audio_spec.validate()?;

    let selected_items: Vec<WorkbenchItem> =
        request.items.into_iter().filter(|i| i.selected).collect();

    if selected_items.is_empty() {
        return Err("ERR::RVC_NO_SELECTED_ITEMS".to_string());
    }

    let output_dir = PathBuf::from(&request.output_dir);
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: create output_dir: {e}"))?;

    let total_items = selected_items.len();
    let total_est_dur: f64 = selected_items.iter().map(|i| i.duration_sec.max(0.0)).sum();

    let disk_info = check_disk_space(
        &request.output_dir,
        total_est_dur,
        &request.audio_spec,
        request.mode,
        total_items,
    );
    if !disk_info.sufficient {
        return Err(format!(
            "ERR::DISK_FULL: available {} MB < estimated required {} MB",
            disk_info.available_bytes / (1024 * 1024),
            disk_info.estimated_required_bytes / (1024 * 1024)
        ));
    }

    emit_log(
        app,
        &request.run_id,
        "info",
        format!(
            "开始处理任务：模式={:?}，素材数={}，目标={}Hz {}声道 {}",
            request.mode,
            total_items,
            request.audio_spec.sample_rate,
            request.audio_spec.channels,
            request.audio_spec.sample_fmt
        ),
    );
    if disk_info.exceeds_standard_wav_4gb {
        emit_log(
            app,
            &request.run_id,
            "warn",
            "预计输出 WAV 文件超过 4GB，已自动启用 RF64 WAV 模式以确保文件完整性。",
        );
    }

    let raw_dir = output_dir.join("raw_audio");
    let extracted_dir = output_dir.join("extracted_audio");
    let normalized_dir =
        if request.retention.keep_normalized_wavs && !request.retention.keep_only_merged {
            output_dir.join("normalized_wav")
        } else {
            output_dir.join(format!(".rvc_tmp_norm_{}", request.run_id))
        };
    let temp_work_dir = output_dir.join(format!(".rvc_tmp_work_{}", request.run_id));
    let _ = std::fs::create_dir_all(&temp_work_dir);

    let mut working_items = selected_items;
    let mut failed_map: HashMap<String, FailedItemSummary> = HashMap::new();
    let mut downloaded_temp_files: Vec<PathBuf> = Vec::new();

    // =========================================================================
    // STAGE 1: Independent Concurrent Download Queue (Modes 1 & 4)
    // =========================================================================
    let needs_download = matches!(
        request.mode,
        RvcProcessMode::DownloadAudioOnly | RvcProcessMode::OneClickFull
    );
    if needs_download {
        let dl_indices: Vec<usize> = working_items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.source_type == MaterialSourceType::Bilibili
                    && item
                        .local_path
                        .as_ref()
                        .map(|p| !Path::new(p).is_file())
                        .unwrap_or(true)
            })
            .map(|(idx, _)| idx)
            .collect();

        if !dl_indices.is_empty() {
            let dl_conc = request.download_concurrency.clamp(1, 8);
            emit_run_progress(
                app,
                &request.run_id,
                "downloading",
                5.0,
                0,
                dl_indices.len(),
                format!("正在下载 B 站音轨（并发 {dl_conc}）..."),
            );

            // Note: Bilibili downloads need the concrete AppHandle<Wry> in production;
            // generic test runtimes use local files only.
            let sem = Arc::new(Semaphore::new(dl_conc));
            let dl_total = dl_indices.len();
            let completed_dl = Arc::new(std::sync::atomic::AtomicUsize::new(0));

            let dl_futures = dl_indices.into_iter().map(|idx| {
                let item = working_items[idx].clone();
                let sem = Arc::clone(&sem);
                let token = cancel_token.clone();
                let app = app.clone();
                let run_id = request.run_id.clone();
                let ffmpeg_path = ffmpeg_path.to_path_buf();
                let raw_dir = raw_dir.clone();
                let completed_dl = Arc::clone(&completed_dl);
                async move {
                    let _permit = sem.acquire_owned().await.ok()?;
                    if token.is_cancelled() {
                        return Some((idx, Err("ERR::CANCELLED".to_string())));
                    }
                    emit_item_update(
                        &app,
                        ItemUpdateEvent {
                            run_id: run_id.clone(),
                            item_id: item.id.clone(),
                            status: MaterialStatus::Downloading,
                            progress: 0.0,
                            local_path: None,
                            normalized_path: None,
                            extracted_path: None,
                            duration_sec: None,
                            format: None,
                            sample_rate: None,
                            channels: None,
                            error: None,
                        },
                    );

                    let bvid = item.bvid.clone().unwrap_or_default();
                    let cid = item.cid.unwrap_or(0);
                    let dl_res = download_bili_for_runtime(
                        &app,
                        &ffmpeg_path,
                        &bvid,
                        cid,
                        &raw_dir,
                        &token,
                        |pct| {
                            emit_item_update(
                                &app,
                                ItemUpdateEvent {
                                    run_id: run_id.clone(),
                                    item_id: item.id.clone(),
                                    status: MaterialStatus::Downloading,
                                    progress: pct,
                                    local_path: None,
                                    normalized_path: None,
                                    extracted_path: None,
                                    duration_sec: None,
                                    format: None,
                                    sample_rate: None,
                                    channels: None,
                                    error: None,
                                },
                            );
                        },
                    )
                    .await;

                    let done = completed_dl.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    let stage_pct = (done as f64 / dl_total as f64) * 40.0;
                    emit_run_progress(
                        &app,
                        &run_id,
                        "downloading",
                        stage_pct,
                        done,
                        dl_total,
                        format!("音轨下载进度 {done}/{dl_total}"),
                    );

                    Some((idx, dl_res))
                }
            });

            let results: Vec<_> = stream::iter(dl_futures)
                .buffer_unordered(dl_conc)
                .collect()
                .await;

            for res in results.into_iter().flatten() {
                let (idx, outcome) = res;
                let item = &mut working_items[idx];
                match outcome {
                    Ok((path, resolved_cid)) => {
                        item.cid = Some(resolved_cid);
                        let path_str = path.to_string_lossy().into_owned();
                        item.local_path = Some(path_str.clone());
                        downloaded_temp_files.push(path.clone());

                        // Probe actual downloaded audio metadata
                        if let Ok(probe) = probe_media_file(ffmpeg_path, &path).await {
                            item.duration_sec = probe.duration_sec;
                            item.format = probe.container_format.clone();
                            item.sample_rate = probe.sample_rate;
                            item.channels = probe.channels;
                            item.has_audio = probe.has_audio;
                            item.audio_tracks = probe.audio_tracks.clone();
                        }

                        let done_status = if request.mode == RvcProcessMode::DownloadAudioOnly {
                            MaterialStatus::Completed
                        } else {
                            MaterialStatus::Pending
                        };
                        item.status = done_status;
                        item.progress = if done_status == MaterialStatus::Completed {
                            100.0
                        } else {
                            35.0
                        };
                        emit_item_update(
                            app,
                            ItemUpdateEvent {
                                run_id: request.run_id.clone(),
                                item_id: item.id.clone(),
                                status: done_status,
                                progress: item.progress,
                                local_path: Some(path_str),
                                normalized_path: None,
                                extracted_path: None,
                                duration_sec: Some(item.duration_sec),
                                format: Some(item.format.clone()),
                                sample_rate: item.sample_rate,
                                channels: item.channels,
                                error: None,
                            },
                        );
                    }
                    Err(err) if err == "ERR::CANCELLED" => {
                        item.status = MaterialStatus::Cancelled;
                        emit_item_update(
                            app,
                            ItemUpdateEvent {
                                run_id: request.run_id.clone(),
                                item_id: item.id.clone(),
                                status: MaterialStatus::Cancelled,
                                progress: 0.0,
                                local_path: None,
                                normalized_path: None,
                                extracted_path: None,
                                duration_sec: None,
                                format: None,
                                sample_rate: None,
                                channels: None,
                                error: Some("已取消".to_string()),
                            },
                        );
                    }
                    Err(err) => {
                        item.status = MaterialStatus::Failed;
                        item.error = Some(err.clone());
                        emit_log(
                            app,
                            &request.run_id,
                            "error",
                            format!("下载失败 [{}]: {}", item.title, err),
                        );
                        emit_item_update(
                            app,
                            ItemUpdateEvent {
                                run_id: request.run_id.clone(),
                                item_id: item.id.clone(),
                                status: MaterialStatus::Failed,
                                progress: 0.0,
                                local_path: None,
                                normalized_path: None,
                                extracted_path: None,
                                duration_sec: None,
                                format: None,
                                sample_rate: None,
                                channels: None,
                                error: Some(err.clone()),
                            },
                        );
                        failed_map.insert(
                            item.id.clone(),
                            FailedItemSummary {
                                id: item.id.clone(),
                                title: item.title.clone(),
                                stage: "downloading".to_string(),
                                error: err,
                            },
                        );
                    }
                }
            }
        }
    }

    if cancel_token.is_cancelled() {
        cleanup_dir_best_effort(&temp_work_dir);
        return Ok(cancelled_result(
            &request.run_id,
            total_items,
            failed_map.into_values().collect(),
            working_items,
        ));
    }

    // Mode 1 completes after download stage!
    if request.mode == RvcProcessMode::DownloadAudioOnly {
        cleanup_dir_best_effort(&temp_work_dir);
        let exported: Vec<String> = working_items
            .iter()
            .filter_map(|i| i.local_path.clone())
            .collect();
        let failed_items: Vec<FailedItemSummary> = failed_map.into_values().collect();
        let succeeded = total_items.saturating_sub(failed_items.len());
        emit_run_progress(
            app,
            &request.run_id,
            "completed",
            100.0,
            succeeded,
            total_items,
            format!("原始音频下载完成：成功 {succeeded}/{total_items}"),
        );
        return Ok(WorkbenchRunResult {
            run_id: request.run_id,
            status: "completed".to_string(),
            total_items,
            succeeded_items: succeeded,
            failed_items,
            merged_output_path: None,
            verification: None,
            exported_files: exported,
            manifest_paths: vec![],
            manifest_entries: vec![],
            prepared_items: working_items,
        });
    }

    // =========================================================================
    // MODE 2: Batch Extract Local Audio (Lossless Priority)
    // =========================================================================
    if request.mode == RvcProcessMode::ExtractLocalAudio {
        let conv_conc = request.convert_concurrency.clamp(1, 6);
        let sem = Arc::new(Semaphore::new(conv_conc));
        let done_ctr = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut exported_files = Vec::new();

        let extract_futs = working_items
            .clone()
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let sem = Arc::clone(&sem);
                let token = cancel_token.clone();
                let app = app.clone();
                let run_id = request.run_id.clone();
                let ffmpeg_path = ffmpeg_path.to_path_buf();
                let extracted_dir = extracted_dir.clone();
                let done_ctr = Arc::clone(&done_ctr);
                async move {
                    let _permit = sem.acquire_owned().await.ok()?;
                    if token.is_cancelled() {
                        return Some((idx, Err("ERR::CANCELLED".to_string())));
                    }
                    let Some(src) = item.local_path.as_deref() else {
                        return Some((idx, Err("ERR::RVC_MISSING_LOCAL_FILE".to_string())));
                    };
                    emit_item_update(
                        &app,
                        ItemUpdateEvent {
                            run_id: run_id.clone(),
                            item_id: item.id.clone(),
                            status: MaterialStatus::Converting,
                            progress: 0.0,
                            local_path: None,
                            normalized_path: None,
                            extracted_path: None,
                            duration_sec: None,
                            format: None,
                            sample_rate: None,
                            channels: None,
                            error: None,
                        },
                    );
                    let stem = format!("{:04}_{}", idx + 1, safe_file_stem(&item.title, idx + 1));
                    let res = extract_audio_lossless(
                        &ffmpeg_path,
                        Path::new(src),
                        &extracted_dir,
                        &stem,
                        item.selected_audio_track,
                        &token,
                        |pct| {
                            emit_item_update(
                                &app,
                                ItemUpdateEvent {
                                    run_id: run_id.clone(),
                                    item_id: item.id.clone(),
                                    status: MaterialStatus::Converting,
                                    progress: pct,
                                    local_path: None,
                                    normalized_path: None,
                                    extracted_path: None,
                                    duration_sec: None,
                                    format: None,
                                    sample_rate: None,
                                    channels: None,
                                    error: None,
                                },
                            );
                        },
                    )
                    .await;
                    let done = done_ctr.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    emit_run_progress(
                        &app,
                        &run_id,
                        "converting",
                        (done as f64 / total_items as f64) * 100.0,
                        done,
                        total_items,
                        format!("音频提取进度 {done}/{total_items}"),
                    );
                    Some((idx, res))
                }
            });

        let outcomes: Vec<_> = stream::iter(extract_futs)
            .buffer_unordered(conv_conc)
            .collect()
            .await;

        for (idx, res) in outcomes.into_iter().flatten() {
            let item = &mut working_items[idx];
            match res {
                Ok(out_path) => {
                    let s = out_path.to_string_lossy().into_owned();
                    item.extracted_path = Some(s.clone());
                    item.status = MaterialStatus::Completed;
                    item.progress = 100.0;
                    exported_files.push(s.clone());
                    emit_item_update(
                        app,
                        ItemUpdateEvent {
                            run_id: request.run_id.clone(),
                            item_id: item.id.clone(),
                            status: MaterialStatus::Completed,
                            progress: 100.0,
                            local_path: None,
                            normalized_path: None,
                            extracted_path: Some(s),
                            duration_sec: None,
                            format: None,
                            sample_rate: None,
                            channels: None,
                            error: None,
                        },
                    );
                }
                Err(e) if e == "ERR::CANCELLED" => {
                    item.status = MaterialStatus::Cancelled;
                }
                Err(e) => {
                    item.status = MaterialStatus::Failed;
                    item.error = Some(e.clone());
                    emit_log(
                        app,
                        &request.run_id,
                        "error",
                        format!("音频提取失败 [{}]: {}", item.title, e),
                    );
                    emit_item_update(
                        app,
                        ItemUpdateEvent {
                            run_id: request.run_id.clone(),
                            item_id: item.id.clone(),
                            status: MaterialStatus::Failed,
                            progress: 0.0,
                            local_path: None,
                            normalized_path: None,
                            extracted_path: None,
                            duration_sec: None,
                            format: None,
                            sample_rate: None,
                            channels: None,
                            error: Some(e.clone()),
                        },
                    );
                    failed_map.insert(
                        item.id.clone(),
                        FailedItemSummary {
                            id: item.id.clone(),
                            title: item.title.clone(),
                            stage: "extracting".to_string(),
                            error: e,
                        },
                    );
                }
            }
        }

        cleanup_dir_best_effort(&temp_work_dir);
        if cancel_token.is_cancelled() {
            return Ok(cancelled_result(
                &request.run_id,
                total_items,
                failed_map.into_values().collect(),
                working_items,
            ));
        }

        let failed_items: Vec<FailedItemSummary> = failed_map.into_values().collect();
        let succeeded = total_items.saturating_sub(failed_items.len());
        return Ok(WorkbenchRunResult {
            run_id: request.run_id,
            status: "completed".to_string(),
            total_items,
            succeeded_items: succeeded,
            failed_items,
            merged_output_path: None,
            verification: None,
            exported_files,
            manifest_paths: vec![],
            manifest_entries: vec![],
            prepared_items: working_items,
        });
    }

    // =========================================================================
    // STAGE 2: Independent Concurrent Audio Normalization Queue (Modes 3 & 4)
    // =========================================================================
    let conv_conc = request.convert_concurrency.clamp(1, 6);
    let sem = Arc::new(Semaphore::new(conv_conc));
    let done_conv = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let force_copy_norm =
        request.retention.keep_normalized_wavs && !request.retention.keep_only_merged;

    emit_run_progress(
        app,
        &request.run_id,
        "converting",
        40.0,
        0,
        total_items,
        format!(
            "正在统一音频规格为 {}Hz {}声道 WAV...",
            request.audio_spec.sample_rate, request.audio_spec.channels
        ),
    );

    let norm_futs = working_items
        .clone()
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let already_failed = failed_map.contains_key(&item.id);
            let sem = Arc::clone(&sem);
            let token = cancel_token.clone();
            let app = app.clone();
            let run_id = request.run_id.clone();
            let ffmpeg_path = ffmpeg_path.to_path_buf();
            let normalized_dir = normalized_dir.clone();
            let spec = request.audio_spec.clone();
            let done_conv = Arc::clone(&done_conv);
            async move {
                if already_failed {
                    return None;
                }
                let _permit = sem.acquire_owned().await.ok()?;
                if token.is_cancelled() {
                    return Some((idx, Err("ERR::CANCELLED".to_string())));
                }

                // Reuse already-normalized WAV if it exists and matches target spec (e.g. retry after decision)
                if let Some(existing_norm) = item.normalized_path.as_deref() {
                    let p = Path::new(existing_norm);
                    if p.is_file() {
                        if let Ok(probe) = probe_media_file(&ffmpeg_path, p).await {
                            if super::audio_ops::matches_target_wav_spec(&probe, &spec, 0) {
                                let done = done_conv
                                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                                    + 1;
                                emit_run_progress(
                                    &app,
                                    &run_id,
                                    "converting",
                                    40.0 + (done as f64 / total_items as f64) * 40.0,
                                    done,
                                    total_items,
                                    format!("规格统一进度 {done}/{total_items}"),
                                );
                                return Some((idx, Ok((p.to_path_buf(), probe))));
                            }
                        }
                    }
                }

                let Some(src) = item.local_path.as_deref() else {
                    return Some((idx, Err("ERR::RVC_MISSING_LOCAL_FILE".to_string())));
                };

                emit_item_update(
                    &app,
                    ItemUpdateEvent {
                        run_id: run_id.clone(),
                        item_id: item.id.clone(),
                        status: MaterialStatus::Converting,
                        progress: 0.0,
                        local_path: None,
                        normalized_path: None,
                        extracted_path: None,
                        duration_sec: None,
                        format: None,
                        sample_rate: None,
                        channels: None,
                        error: None,
                    },
                );

                let out_name = format!(
                    "{:04}_{}.wav",
                    idx + 1,
                    safe_file_stem(&item.title, idx + 1)
                );
                let out_path = normalized_dir.join(out_name);

                let res = normalize_audio_to_wav(
                    &ffmpeg_path,
                    Path::new(src),
                    &out_path,
                    item.selected_audio_track,
                    &spec,
                    force_copy_norm,
                    &token,
                    |pct| {
                        emit_item_update(
                            &app,
                            ItemUpdateEvent {
                                run_id: run_id.clone(),
                                item_id: item.id.clone(),
                                status: MaterialStatus::Converting,
                                progress: pct,
                                local_path: None,
                                normalized_path: None,
                                extracted_path: None,
                                duration_sec: None,
                                format: None,
                                sample_rate: None,
                                channels: None,
                                error: None,
                            },
                        );
                    },
                )
                .await;

                let done = done_conv.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                emit_run_progress(
                    &app,
                    &run_id,
                    "converting",
                    40.0 + (done as f64 / total_items as f64) * 40.0,
                    done,
                    total_items,
                    format!("规格统一进度 {done}/{total_items}"),
                );

                Some((idx, res))
            }
        });

    let norm_results: Vec<_> = stream::iter(norm_futs)
        .buffer_unordered(conv_conc)
        .collect()
        .await;

    let mut actual_durations: HashMap<String, f64> = HashMap::new();
    for (idx, res) in norm_results.into_iter().flatten() {
        let item = &mut working_items[idx];
        match res {
            Ok((wav_path, probe)) => {
                let wav_str = wav_path.to_string_lossy().into_owned();
                item.normalized_path = Some(wav_str.clone());
                item.duration_sec = probe.duration_sec;
                actual_durations.insert(item.id.clone(), probe.duration_sec);
                item.status = MaterialStatus::Merging;
                item.progress = 85.0;
                emit_item_update(
                    app,
                    ItemUpdateEvent {
                        run_id: request.run_id.clone(),
                        item_id: item.id.clone(),
                        status: MaterialStatus::Merging,
                        progress: 85.0,
                        local_path: None,
                        normalized_path: Some(wav_str),
                        extracted_path: None,
                        duration_sec: Some(probe.duration_sec),
                        format: None,
                        sample_rate: None,
                        channels: None,
                        error: None,
                    },
                );
            }
            Err(e) if e == "ERR::CANCELLED" => {
                item.status = MaterialStatus::Cancelled;
            }
            Err(e) => {
                item.status = MaterialStatus::Failed;
                item.error = Some(e.clone());
                emit_log(
                    app,
                    &request.run_id,
                    "error",
                    format!("规格统一失败 [{}]: {}", item.title, e),
                );
                emit_item_update(
                    app,
                    ItemUpdateEvent {
                        run_id: request.run_id.clone(),
                        item_id: item.id.clone(),
                        status: MaterialStatus::Failed,
                        progress: 0.0,
                        local_path: None,
                        normalized_path: None,
                        extracted_path: None,
                        duration_sec: None,
                        format: None,
                        sample_rate: None,
                        channels: None,
                        error: Some(e.clone()),
                    },
                );
                failed_map.insert(
                    item.id.clone(),
                    FailedItemSummary {
                        id: item.id.clone(),
                        title: item.title.clone(),
                        stage: "converting".to_string(),
                        error: e,
                    },
                );
            }
        }
    }

    if cancel_token.is_cancelled() {
        cleanup_temp_outputs(
            &request.retention,
            &normalized_dir,
            &temp_work_dir,
            &downloaded_temp_files,
        );
        return Ok(cancelled_result(
            &request.run_id,
            total_items,
            failed_map.into_values().collect(),
            working_items,
        ));
    }

    // =========================================================================
    // PRE-MERGE FAILURE GATE (NEVER silently omit failed items!)
    // =========================================================================
    let failed_items: Vec<FailedItemSummary> = failed_map.values().cloned().collect();
    if !failed_items.is_empty() && request.failed_item_policy == FailedItemPolicy::AskBeforeMerge {
        emit_log(
            app,
            &request.run_id,
            "warn",
            format!(
                "有 {} 个素材处理失败，已暂停合并等待用户确认处理方式（严禁静默遗漏）。",
                failed_items.len()
            ),
        );
        cleanup_dir_best_effort(&temp_work_dir);
        return Ok(WorkbenchRunResult {
            run_id: request.run_id,
            status: "awaiting_merge_decision".to_string(),
            total_items,
            succeeded_items: total_items.saturating_sub(failed_items.len()),
            failed_items,
            merged_output_path: None,
            verification: None,
            exported_files: vec![],
            manifest_paths: vec![],
            manifest_entries: vec![],
            prepared_items: working_items,
        });
    }

    // Collect ordered ready WAVs preserving exact queue order!
    let ready_items: Vec<&WorkbenchItem> = working_items
        .iter()
        .filter(|i| !failed_map.contains_key(&i.id) && i.normalized_path.is_some())
        .collect();

    if ready_items.is_empty() {
        cleanup_temp_outputs(
            &request.retention,
            &normalized_dir,
            &temp_work_dir,
            &downloaded_temp_files,
        );
        return Ok(WorkbenchRunResult {
            run_id: request.run_id,
            status: "failed".to_string(),
            total_items,
            succeeded_items: 0,
            failed_items,
            merged_output_path: None,
            verification: None,
            exported_files: vec![],
            manifest_paths: vec![],
            manifest_entries: vec![],
            prepared_items: working_items,
        });
    }

    // =========================================================================
    // STAGE 3: Streaming Disk-Backed WAV Concatenation (Exact Queue Order)
    // =========================================================================
    let silence_path = if request.audio_spec.inter_clip_silence_ms > 0 && ready_items.len() > 1 {
        let sil_file = temp_work_dir.join("inter_clip_silence.wav");
        Some(
            generate_silence_wav(
                ffmpeg_path,
                &sil_file,
                request.audio_spec.inter_clip_silence_ms,
                &request.audio_spec,
                &cancel_token,
            )
            .await?,
        )
    } else {
        None
    };

    let mut ordered_wavs: Vec<PathBuf> = Vec::with_capacity(ready_items.len());
    let mut manifest_entries: Vec<ManifestEntry> = Vec::with_capacity(ready_items.len());
    let mut cursor_sec = 0.0f64;
    let gap_sec = f64::from(request.audio_spec.inter_clip_silence_ms) / 1000.0;

    for (order_idx, item) in ready_items.iter().enumerate() {
        if order_idx > 0 && gap_sec > 0.0 {
            cursor_sec += gap_sec;
        }
        let wav_path = PathBuf::from(item.normalized_path.as_ref().unwrap());
        let dur = actual_durations
            .get(&item.id)
            .copied()
            .unwrap_or(item.duration_sec.max(0.0));
        let start_sec = cursor_sec;
        let end_sec = cursor_sec + dur;
        cursor_sec = end_sec;

        ordered_wavs.push(wav_path);
        manifest_entries.push(ManifestEntry {
            order: order_idx + 1,
            id: item.id.clone(),
            title: item.title.clone(),
            source_type: item.source_type.clone(),
            source_ref: item
                .source_url
                .clone()
                .or_else(|| item.local_path.clone())
                .unwrap_or_default(),
            start_sec,
            end_sec,
            duration_sec: dur,
            start_timecode: format_timecode(start_sec),
            end_timecode: format_timecode(end_sec),
            sample_rate: request.audio_spec.sample_rate,
            channels: request.audio_spec.channels,
            original_format: item.format.clone(),
        });
    }

    let expected_total_sec = cursor_sec;
    let ready_count = ready_items.len();
    let merged_output_path = resolve_merged_output_path(&output_dir, &request.output_filename);

    emit_run_progress(
        app,
        &request.run_id,
        "merging",
        82.0,
        0,
        ready_count,
        format!(
            "正在流式拼接 {} 个音频（预计总时长 {}）...",
            ready_count,
            format_timecode(expected_total_sec)
        ),
    );

    let run_id_ref = request.run_id.clone();
    let app_for_merge = app.clone();
    let merge_res = concat_wav_files(
        ffmpeg_path,
        &ordered_wavs,
        &merged_output_path,
        silence_path.as_deref(),
        &temp_work_dir,
        expected_total_sec,
        &cancel_token,
        |pct| {
            emit_run_progress(
                &app_for_merge,
                &run_id_ref,
                "merging",
                82.0 + pct * 0.14,
                ready_count,
                ready_count,
                format!("音频拼接中 {:.0}%...", pct),
            );
        },
    )
    .await;

    if let Err(err) = merge_res {
        cleanup_temp_outputs(
            &request.retention,
            &normalized_dir,
            &temp_work_dir,
            &downloaded_temp_files,
        );
        if err == "ERR::CANCELLED" {
            return Ok(cancelled_result(
                &request.run_id,
                total_items,
                failed_items,
                working_items,
            ));
        }
        emit_log(
            app,
            &request.run_id,
            "error",
            format!("音频合并失败: {err}"),
        );
        return Err(err);
    }

    // =========================================================================
    // STAGE 4: Output Verification & Manifest Export & Retention Cleanup
    // =========================================================================
    emit_run_progress(
        app,
        &request.run_id,
        "verifying",
        97.0,
        ready_count,
        ready_count,
        "正在校验输出 WAV 完整性与时长...",
    );

    let verification = verify_merged_output(
        ffmpeg_path,
        &merged_output_path,
        expected_total_sec,
        &request.audio_spec,
    )
    .await?;

    if verification.valid {
        emit_log(
            app,
            &request.run_id,
            "info",
            format!(
                "输出校验通过：{} ({} Hz, {} 声道, {}, 实际时长 {})",
                merged_output_path.display(),
                verification.sample_rate,
                verification.channels,
                verification.codec_name,
                format_timecode(verification.actual_duration_sec)
            ),
        );
    } else if let Some(warn) = &verification.warning {
        emit_log(
            app,
            &request.run_id,
            "warn",
            format!("输出校验警告: {warn}"),
        );
    }

    let manifest_paths = export_manifests(
        &merged_output_path,
        request.retention.export_manifest,
        &manifest_entries,
    )?;

    // Mark succeeded items completed
    for item in &mut working_items {
        if !failed_map.contains_key(&item.id) && item.normalized_path.is_some() {
            item.status = MaterialStatus::Completed;
            item.progress = 100.0;
            emit_item_update(
                app,
                ItemUpdateEvent {
                    run_id: request.run_id.clone(),
                    item_id: item.id.clone(),
                    status: MaterialStatus::Completed,
                    progress: 100.0,
                    local_path: item.local_path.clone(),
                    normalized_path: item.normalized_path.clone(),
                    extracted_path: None,
                    duration_sec: Some(item.duration_sec),
                    format: None,
                    sample_rate: None,
                    channels: None,
                    error: None,
                },
            );
        }
    }

    cleanup_temp_outputs(
        &request.retention,
        &normalized_dir,
        &temp_work_dir,
        &downloaded_temp_files,
    );

    let merged_str = merged_output_path.to_string_lossy().into_owned();
    let succeeded_items = ready_count;

    emit_run_progress(
        app,
        &request.run_id,
        "completed",
        100.0,
        succeeded_items,
        total_items,
        format!(
            "全部完成：合并 {} 个素材，输出时长 {}",
            succeeded_items,
            format_timecode(verification.actual_duration_sec)
        ),
    );

    Ok(WorkbenchRunResult {
        run_id: request.run_id,
        status: "completed".to_string(),
        total_items,
        succeeded_items,
        failed_items,
        merged_output_path: Some(merged_str.clone()),
        verification: Some(verification),
        exported_files: vec![merged_str],
        manifest_paths,
        manifest_entries,
        prepared_items: working_items,
    })
}

/// Dispatches Bilibili audio downloads for concrete Wry runtime; returns an explicit error on
/// mock runtimes (which test local pipelines offline).
async fn download_bili_for_runtime<R: tauri::Runtime, F: FnMut(f64) + Send>(
    app: &AppHandle<R>,
    ffmpeg_path: &Path,
    bvid: &str,
    cid: i64,
    raw_dir: &Path,
    cancel_token: &CancellationToken,
    on_progress: F,
) -> Result<(PathBuf, i64), String> {
    use std::any::Any;
    if let Some(wry_app) = (app as &dyn Any).downcast_ref::<AppHandle>() {
        download_bili_audio_track(
            wry_app,
            ffmpeg_path,
            bvid,
            cid,
            raw_dir,
            cancel_token,
            on_progress,
        )
        .await
    } else {
        Err("ERR::RVC_BILIBILI_UNAVAILABLE_IN_MOCK_RUNTIME".to_string())
    }
}

/// Exports timeline manifests (JSON and/or UTF-8 BOM CSV) alongside the merged WAV file.
pub fn export_manifests(
    merged_wav_path: &Path,
    format: ManifestFormat,
    entries: &[ManifestEntry],
) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    let stem = merged_wav_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "manifest".to_string());
    let parent = merged_wav_path.parent().unwrap_or_else(|| Path::new("."));

    if matches!(format, ManifestFormat::Json | ManifestFormat::Both) {
        let json_path = parent.join(format!("{stem}.manifest.json"));
        let content = serde_json::to_string_pretty(entries)
            .map_err(|e| format!("ERR::RVC_SERDE_ERROR: {e}"))?;
        std::fs::write(&json_path, content)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: write json manifest: {e}"))?;
        written.push(json_path.to_string_lossy().into_owned());
    }

    if matches!(format, ManifestFormat::Csv | ManifestFormat::Both) {
        let csv_path = parent.join(format!("{stem}.manifest.csv"));
        let mut csv = String::from("\u{FEFF}order,id,title,source_type,source_ref,start_sec,end_sec,duration_sec,start_timecode,end_timecode,sample_rate,channels,original_format\n");
        for e in entries {
            csv.push_str(&format!(
                "{},{},{},{:?},{},{:.3},{:.3},{:.3},{},{},{},{},{}\n",
                e.order,
                csv_escape(&e.id),
                csv_escape(&e.title),
                e.source_type,
                csv_escape(&e.source_ref),
                e.start_sec,
                e.end_sec,
                e.duration_sec,
                e.start_timecode,
                e.end_timecode,
                e.sample_rate,
                e.channels,
                csv_escape(&e.original_format),
            ));
        }
        std::fs::write(&csv_path, csv)
            .map_err(|e| format!("ERR::RVC_IO_ERROR: write csv manifest: {e}"))?;
        written.push(csv_path.to_string_lossy().into_owned());
    }

    Ok(written)
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Removes temporary directories and (only if explicitly requested) downloaded Bilibili raw files.
///
/// SAFETY: User-imported local files are NEVER in `downloaded_temp_files` and are NEVER deleted.
fn cleanup_temp_outputs(
    retention: &RetentionPolicy,
    normalized_dir: &Path,
    temp_work_dir: &Path,
    downloaded_temp_files: &[PathBuf],
) {
    cleanup_dir_best_effort(temp_work_dir);
    if retention.keep_only_merged || !retention.keep_normalized_wavs {
        cleanup_dir_best_effort(normalized_dir);
    }
    if retention.keep_only_merged || !retention.keep_original_downloads {
        for p in downloaded_temp_files {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn cleanup_dir_best_effort(dir: &Path) {
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn cancelled_result(
    run_id: &str,
    total_items: usize,
    failed_items: Vec<FailedItemSummary>,
    prepared_items: Vec<WorkbenchItem>,
) -> WorkbenchRunResult {
    WorkbenchRunResult {
        run_id: run_id.to_string(),
        status: "cancelled".to_string(),
        total_items,
        succeeded_items: 0,
        failed_items,
        merged_output_path: None,
        verification: None,
        exported_files: vec![],
        manifest_paths: vec![],
        manifest_entries: vec![],
        prepared_items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rvc::audio_ops::run_ffmpeg_cancellable;
    use crate::rvc::models::AudioSpecConfig;
    use crate::rvc::probe::resolve_usable_ffmpeg_path;

    async fn gen_test_clip(
        ffmpeg: &Path,
        path: &Path,
        freq: u32,
        sr: u32,
        ch: u16,
        dur: f64,
        codec: &str,
    ) {
        let cancel = CancellationToken::new();
        run_ffmpeg_cancellable(
            ffmpeg,
            &[
                "-hide_banner".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!("sine=frequency={freq}:sample_rate={sr}:duration={dur}"),
                "-ac".into(),
                ch.to_string(),
                "-c:a".into(),
                codec.into(),
                "-y".into(),
                path.to_string_lossy().into_owned(),
            ],
            None,
            &cancel,
            |_, _| {},
        )
        .await
        .unwrap();
    }

    fn make_local_item(id: &str, title: &str, path: &Path, idx: usize, dur: f64) -> WorkbenchItem {
        WorkbenchItem {
            id: id.into(),
            title: title.into(),
            source_type: MaterialSourceType::LocalAudio,
            source_label: "本地音频".into(),
            local_path: Some(path.to_string_lossy().into_owned()),
            bvid: None,
            cid: None,
            ep_id: None,
            page: None,
            source_url: None,
            cover_url: None,
            original_index: idx,
            selected: true,
            duration_sec: dur,
            format: "wav".into(),
            sample_rate: None,
            channels: None,
            audio_tracks: vec![],
            selected_audio_track: 0,
            has_audio: true,
            status: MaterialStatus::Pending,
            progress: 0.0,
            error: None,
            normalized_path: None,
            extracted_path: None,
        }
    }

    /// Tests:
    /// - 100 short audio files concatenated in exact order with manifest export
    /// - User local files preserved untouched even when `keep_only_merged = true`
    #[tokio::test]
    async fn pipeline_processes_100_short_clips_and_exports_manifests() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        let out_dir = dir.path().join("out");
        std::fs::create_dir_all(&src_dir).unwrap();

        // Generate 4 base clips with different sample rates/channels, copy to 100 files
        let base_a = src_dir.join("base_a.wav");
        let base_b = src_dir.join("base_b.flac");
        gen_test_clip(&ffmpeg, &base_a, 440, 44100, 2, 0.25, "pcm_s16le").await;
        gen_test_clip(&ffmpeg, &base_b, 660, 22050, 1, 0.25, "flac").await;

        let mut items = Vec::with_capacity(100);
        for i in 0..100 {
            let (src, ext) = if i % 2 == 0 {
                (&base_a, "wav")
            } else {
                (&base_b, "flac")
            };
            let dest = src_dir.join(format!("第{}期_素材.{ext}", i + 1));
            std::fs::copy(src, &dest).unwrap();
            items.push(make_local_item(
                &format!("item-{i}"),
                &format!("第{}期_素材", i + 1),
                &dest,
                i,
                0.25,
            ));
        }

        let app = tauri::test::mock_app();
        let req = WorkbenchRunRequest {
            run_id: "test-100".into(),
            mode: RvcProcessMode::OneClickFull,
            items,
            audio_spec: AudioSpecConfig {
                sample_rate: 40000,
                channels: 1,
                ..Default::default()
            },
            retention: RetentionPolicy {
                keep_original_downloads: false,
                keep_normalized_wavs: false,
                keep_only_merged: true,
                export_manifest: ManifestFormat::Both,
            },
            output_dir: out_dir.to_string_lossy().into_owned(),
            output_filename: "rvc_100_clips".into(),
            download_concurrency: 2,
            convert_concurrency: 4,
            failed_item_policy: FailedItemPolicy::AskBeforeMerge,
        };

        let result = execute_workbench_pipeline_with_ffmpeg(
            app.handle(),
            &ffmpeg,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(result.status, "completed");
        assert_eq!(result.succeeded_items, 100);
        assert!(result.failed_items.is_empty());
        assert_eq!(result.manifest_paths.len(), 2);
        assert_eq!(result.manifest_entries.len(), 100);
        assert_eq!(result.manifest_entries[0].title, "第1期_素材");
        assert_eq!(result.manifest_entries[99].title, "第100期_素材");

        let ver = result.verification.unwrap();
        assert!(ver.valid, "verification failed: {ver:?}");
        assert_eq!(ver.sample_rate, 40000);
        assert_eq!(ver.channels, 1);
        assert!((ver.actual_duration_sec - 25.0).abs() < 0.6);

        // User-imported local files must NEVER be deleted
        assert!(src_dir.join("第1期_素材.wav").exists());
        assert!(src_dir.join("第100期_素材.flac").exists());
    }

    /// Tests pre-merge failure gate: a corrupt file pauses merge with `awaiting_merge_decision`
    /// instead of crashing or silently omitting the failed item; re-running with `SkipFailed`
    /// merges the remaining valid items cleanly.
    #[tokio::test]
    async fn pipeline_pauses_on_corrupt_item_then_merges_when_user_confirms_skip() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good.wav");
        let corrupt = dir.path().join("corrupt.wav");
        gen_test_clip(&ffmpeg, &good, 440, 48000, 1, 1.0, "pcm_s16le").await;
        std::fs::write(&corrupt, b"not a valid audio file at all").unwrap();

        let out_dir = dir.path().join("out");
        let app = tauri::test::mock_app();

        let req = WorkbenchRunRequest {
            run_id: "test-corrupt".into(),
            mode: RvcProcessMode::MergeExisting,
            items: vec![
                make_local_item("ok1", "正常音频", &good, 0, 1.0),
                make_local_item("bad1", "损坏音频", &corrupt, 1, 1.0),
            ],
            audio_spec: AudioSpecConfig::default(),
            retention: RetentionPolicy::default(),
            output_dir: out_dir.to_string_lossy().into_owned(),
            output_filename: "merged.wav".into(),
            download_concurrency: 2,
            convert_concurrency: 2,
            failed_item_policy: FailedItemPolicy::AskBeforeMerge,
        };

        let first = execute_workbench_pipeline_with_ffmpeg(
            app.handle(),
            &ffmpeg,
            req.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(first.status, "awaiting_merge_decision");
        assert_eq!(first.failed_items.len(), 1);
        assert_eq!(first.failed_items[0].id, "bad1");
        assert!(first.merged_output_path.is_none());

        // User explicitly chooses to skip failed items and merge
        let mut req2 = req;
        req2.run_id = "test-corrupt-skip".into();
        req2.failed_item_policy = FailedItemPolicy::SkipFailed;
        let second = execute_workbench_pipeline_with_ffmpeg(
            app.handle(),
            &ffmpeg,
            req2,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(second.status, "completed");
        assert_eq!(second.succeeded_items, 1);
        assert!(second.verification.unwrap().valid);
    }

    /// Tests cancellation during processing.
    #[tokio::test]
    async fn pipeline_respects_cancellation_token() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good.wav");
        gen_test_clip(&ffmpeg, &good, 440, 48000, 1, 1.0, "pcm_s16le").await;
        let out_dir = dir.path().join("out");
        let app = tauri::test::mock_app();

        let token = CancellationToken::new();
        token.cancel();

        let req = WorkbenchRunRequest {
            run_id: "test-cancel".into(),
            mode: RvcProcessMode::MergeExisting,
            items: vec![make_local_item("ok1", "音频1", &good, 0, 1.0)],
            audio_spec: AudioSpecConfig::default(),
            retention: RetentionPolicy::default(),
            output_dir: out_dir.to_string_lossy().into_owned(),
            output_filename: "cancelled.wav".into(),
            download_concurrency: 2,
            convert_concurrency: 2,
            failed_item_policy: FailedItemPolicy::AskBeforeMerge,
        };

        let res = execute_workbench_pipeline_with_ffmpeg(app.handle(), &ffmpeg, req, token)
            .await
            .unwrap();
        assert_eq!(res.status, "cancelled");
        assert!(res.merged_output_path.is_none());
    }

    /// Tests Mode 2: lossless audio extraction from a real generated local MP4 (H.264 + AAC).
    #[tokio::test]
    async fn pipeline_extracts_audio_from_local_mp4_losslessly() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let mp4_path = dir.path().join("测试视频_MP4.mp4");
        let cancel = CancellationToken::new();

        // Generate a 1.2s MP4 with both video (color) and audio (sine AAC 44.1kHz stereo)
        run_ffmpeg_cancellable(
            &ffmpeg,
            &[
                "-hide_banner".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "color=c=black:s=160x90:d=1.2".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "sine=frequency=520:sample_rate=44100:duration=1.2".into(),
                "-c:v".into(),
                "libx264".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "128k".into(),
                "-ac".into(),
                "2".into(),
                "-shortest".into(),
                "-y".into(),
                mp4_path.to_string_lossy().into_owned(),
            ],
            None,
            &cancel,
            |_, _| {},
        )
        .await
        .unwrap();

        let probe = probe_media_file(&ffmpeg, &mp4_path).await.unwrap();
        assert!(probe.has_video);
        assert!(probe.has_audio);
        assert_eq!(probe.primary_audio_codec.as_deref(), Some("aac"));

        let out_dir = dir.path().join("out");
        let app = tauri::test::mock_app();
        let mut item = make_local_item("mp4-1", "测试视频_MP4", &mp4_path, 0, probe.duration_sec);
        item.source_type = MaterialSourceType::LocalVideo;

        let req = WorkbenchRunRequest {
            run_id: "test-extract-mp4".into(),
            mode: RvcProcessMode::ExtractLocalAudio,
            items: vec![item],
            audio_spec: AudioSpecConfig::default(),
            retention: RetentionPolicy::default(),
            output_dir: out_dir.to_string_lossy().into_owned(),
            output_filename: "unused.wav".into(),
            download_concurrency: 2,
            convert_concurrency: 2,
            failed_item_policy: FailedItemPolicy::AskBeforeMerge,
        };

        let res = execute_workbench_pipeline_with_ffmpeg(
            app.handle(),
            &ffmpeg,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(res.status, "completed");
        assert_eq!(res.succeeded_items, 1);
        assert_eq!(res.exported_files.len(), 1);
        let extracted_path = PathBuf::from(&res.exported_files[0]);
        assert!(extracted_path.is_file());
        assert_eq!(
            extracted_path.extension().and_then(|e| e.to_str()),
            Some("m4a"),
            "AAC audio in MP4 should stream-copy losslessly to .m4a"
        );
        let extracted_probe = probe_media_file(&ffmpeg, &extracted_path).await.unwrap();
        assert!(!extracted_probe.has_video);
        assert!(extracted_probe.has_audio);
        assert_eq!(extracted_probe.primary_audio_codec.as_deref(), Some("aac"));
        assert!((extracted_probe.duration_sec - 1.2).abs() < 0.25);
    }

    /// Tests mixed WAV + MP3 + M4A formats with different sample rates & channels AND
    /// verifies custom drag-and-drop reorder produces matching manifest timeline & merged output.
    #[tokio::test]
    async fn pipeline_merges_mixed_wav_mp3_m4a_in_reordered_sequence() {
        let Some(ffmpeg) = resolve_usable_ffmpeg_path(Path::new("ffmpeg")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("第1期.wav");
        let mp3_path = dir.path().join("第2期.mp3");
        let m4a_path = dir.path().join("第10期.m4a");

        // Distinct durations & heterogeneous specs
        gen_test_clip(&ffmpeg, &wav_path, 440, 22050, 1, 0.6, "pcm_s16le").await;
        gen_test_clip(&ffmpeg, &mp3_path, 660, 44100, 2, 1.2, "libmp3lame").await;
        gen_test_clip(&ffmpeg, &m4a_path, 880, 48000, 2, 1.8, "aac").await;

        let p_wav = probe_media_file(&ffmpeg, &wav_path).await.unwrap();
        let p_mp3 = probe_media_file(&ffmpeg, &mp3_path).await.unwrap();
        let p_m4a = probe_media_file(&ffmpeg, &m4a_path).await.unwrap();

        // Simulate user drag-reordering: [第10期.m4a (1.8s), 第1期.wav (0.6s), 第2期.mp3 (1.2s)]
        let reordered_items = vec![
            make_local_item("m4a", "第10期", &m4a_path, 2, p_m4a.duration_sec),
            make_local_item("wav", "第1期", &wav_path, 0, p_wav.duration_sec),
            make_local_item("mp3", "第2期", &mp3_path, 1, p_mp3.duration_sec),
        ];

        let out_dir = dir.path().join("out");
        let app = tauri::test::mock_app();
        let req = WorkbenchRunRequest {
            run_id: "test-mixed-reorder".into(),
            mode: RvcProcessMode::MergeExisting,
            items: reordered_items,
            audio_spec: AudioSpecConfig {
                sample_rate: 48000,
                channels: 1,
                inter_clip_silence_ms: 200,
                ..Default::default()
            },
            retention: RetentionPolicy {
                export_manifest: ManifestFormat::Json,
                ..Default::default()
            },
            output_dir: out_dir.to_string_lossy().into_owned(),
            output_filename: "reordered_mixed.wav".into(),
            download_concurrency: 2,
            convert_concurrency: 2,
            failed_item_policy: FailedItemPolicy::AskBeforeMerge,
        };

        let res = execute_workbench_pipeline_with_ffmpeg(
            app.handle(),
            &ffmpeg,
            req,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(res.status, "completed");
        assert_eq!(res.succeeded_items, 3);
        assert_eq!(res.manifest_entries.len(), 3);
        // Verify exact reordered sequence in manifest
        assert_eq!(res.manifest_entries[0].title, "第10期");
        assert_eq!(res.manifest_entries[1].title, "第1期");
        assert_eq!(res.manifest_entries[2].title, "第2期");
        // Verify inter-clip 200ms silence gap offsets
        assert!(
            (res.manifest_entries[1].start_sec - (res.manifest_entries[0].end_sec + 0.2)).abs()
                < 0.01
        );
        assert!(
            (res.manifest_entries[2].start_sec - (res.manifest_entries[1].end_sec + 0.2)).abs()
                < 0.01
        );

        let ver = res.verification.unwrap();
        assert!(ver.valid, "verification failed: {ver:?}");
        assert_eq!(ver.sample_rate, 48000);
        assert_eq!(ver.channels, 1);
        // Expected total: 1.8 + 0.2 + 0.6 + 0.2 + 1.2 = 4.0s
        assert!((ver.actual_duration_sec - 4.0).abs() < 0.25);
    }
}
