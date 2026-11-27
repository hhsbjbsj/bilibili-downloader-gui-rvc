//! Crash-safe JSON persistence for the RVC Audio Material Workbench.
//!
//! Reuses `utils::locked_json` (inter-process file lock + atomic write + corruption quarantine)
//! so queue state, settings, and interrupted runs survive abnormal exits without losing user work.

use super::models::{MaterialStatus, WorkbenchSessionSnapshot};
use crate::utils::locked_json;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const SESSION_FILE: &str = "rvc-workbench-session.json";
const SNAPSHOT_KEY: &str = "snapshot";

/// Resolves the canonical workbench session store path inside `app_data_dir()`.
pub fn session_store_path<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join(SESSION_FILE))
        .map_err(|e| format!("ERR::RVC_IO_ERROR: resolve app_data_dir: {e}"))
}

/// Saves a workbench snapshot atomically to `path`.
pub fn save_snapshot_at(path: &Path, snapshot: &WorkbenchSessionSnapshot) -> Result<(), String> {
    let serialized =
        serde_json::to_value(snapshot).map_err(|e| format!("ERR::RVC_SERDE_ERROR: {e}"))?;
    locked_json::with_json_mut(path, |doc| {
        doc[SNAPSHOT_KEY] = serialized;
        Ok(())
    })
    .map_err(|e| format!("ERR::RVC_SESSION_SAVE_FAILED: {e}"))
}

/// Loads the persisted workbench snapshot from `path`.
///
/// If the previous process exited abnormally while a run was active (`was_running == true`),
/// any item left in a transient in-flight state (`downloading`, `converting`, `merging`, `parsing`)
/// is reset to `pending` so the user can resume cleanly without restarting from scratch.
pub fn load_snapshot_at(path: &Path) -> Result<Option<WorkbenchSessionSnapshot>, String> {
    let raw = locked_json::with_json(path, |doc| Ok(doc.get(SNAPSHOT_KEY).cloned()))
        .map_err(|e| format!("ERR::RVC_SESSION_LOAD_FAILED: {e}"))?;

    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }

    let mut snapshot: WorkbenchSessionSnapshot =
        serde_json::from_value(value).map_err(|e| format!("ERR::RVC_SERDE_ERROR: {e}"))?;

    // Normalize interrupted transient states for safe recovery.
    let mut had_inflight = snapshot.was_running;
    for item in &mut snapshot.items {
        if matches!(
            item.status,
            MaterialStatus::Parsing
                | MaterialStatus::Downloading
                | MaterialStatus::Converting
                | MaterialStatus::Merging
        ) {
            had_inflight = true;
            item.status = MaterialStatus::Pending;
            item.progress = 0.0;
        }
    }
    snapshot.was_running = had_inflight;

    Ok(Some(snapshot))
}

/// Clears the persisted workbench snapshot.
pub fn clear_snapshot_at(path: &Path) -> Result<(), String> {
    locked_json::with_json_mut(path, |doc| {
        if let Some(obj) = doc.as_object_mut() {
            obj.remove(SNAPSHOT_KEY);
        }
        Ok(())
    })
    .map_err(|e| format!("ERR::RVC_SESSION_CLEAR_FAILED: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rvc::models::{MaterialSourceType, WorkbenchItem};

    #[test]
    fn snapshot_roundtrip_and_crash_recovery_resets_inflight_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SESSION_FILE);

        let snap = WorkbenchSessionSnapshot {
            items: vec![
                WorkbenchItem {
                    id: "1".into(),
                    title: "done".into(),
                    source_type: MaterialSourceType::LocalAudio,
                    source_label: "本地音频".into(),
                    local_path: Some("C:/a.wav".into()),
                    bvid: None,
                    cid: None,
                    ep_id: None,
                    page: None,
                    source_url: None,
                    cover_url: None,
                    original_index: 0,
                    selected: true,
                    duration_sec: 10.0,
                    format: "wav".into(),
                    sample_rate: Some(48000),
                    channels: Some(1),
                    audio_tracks: vec![],
                    selected_audio_track: 0,
                    has_audio: true,
                    status: MaterialStatus::Completed,
                    progress: 100.0,
                    error: None,
                    normalized_path: Some("C:/norm/1.wav".into()),
                    extracted_path: None,
                },
                WorkbenchItem {
                    id: "2".into(),
                    title: "interrupted".into(),
                    source_type: MaterialSourceType::Bilibili,
                    source_label: "B站".into(),
                    local_path: None,
                    bvid: Some("BV1xx".into()),
                    cid: Some(123),
                    ep_id: None,
                    page: Some(1),
                    source_url: None,
                    cover_url: None,
                    original_index: 1,
                    selected: true,
                    duration_sec: 20.0,
                    format: "dash".into(),
                    sample_rate: None,
                    channels: None,
                    audio_tracks: vec![],
                    selected_audio_track: 0,
                    has_audio: true,
                    status: MaterialStatus::Downloading,
                    progress: 45.0,
                    error: None,
                    normalized_path: None,
                    extracted_path: None,
                },
            ],
            was_running: true,
            output_dir: "C:/out".into(),
            output_filename: "dataset.wav".into(),
            ..Default::default()
        };

        save_snapshot_at(&path, &snap).unwrap();
        let loaded = load_snapshot_at(&path).unwrap().unwrap();
        assert!(loaded.was_running);
        assert_eq!(loaded.items[0].status, MaterialStatus::Completed);
        assert_eq!(loaded.items[1].status, MaterialStatus::Pending);
        assert_eq!(loaded.items[1].progress, 0.0);

        clear_snapshot_at(&path).unwrap();
        assert!(load_snapshot_at(&path).unwrap().is_none());
    }
}
