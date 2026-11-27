/**
 * Typed Tauri IPC bindings for the RVC Audio Material Workbench.
 */

import { invoke } from '@tauri-apps/api/core'
import type {
  AudioSpecConfig,
  BiliBatchParseResult,
  DiskSpaceInfo,
  MediaProbeResult,
  RvcProcessMode,
  WorkbenchRunRequest,
  WorkbenchRunResult,
  WorkbenchSessionSnapshot,
} from '../types'

export async function probeLocalFiles(
  paths: string[],
): Promise<MediaProbeResult[]> {
  return invoke<MediaProbeResult[]>('rvc_probe_local_files', { paths })
}

export async function getDefaultOutputDir(): Promise<string> {
  return invoke<string>('rvc_default_output_dir')
}

export async function scanLocalFolder(
  folderPath: string,
  recursive = true,
): Promise<MediaProbeResult[]> {
  return invoke<MediaProbeResult[]>('rvc_scan_local_folder', {
    folderPath,
    recursive,
  })
}

export async function parseBilibiliBatch(
  rawInput: string,
  expandCollection = false,
  maxListItems = 150,
): Promise<BiliBatchParseResult> {
  return invoke<BiliBatchParseResult>('rvc_parse_bilibili_batch', {
    rawInput,
    expandCollection,
    maxListItems,
  })
}

export async function runRvcPipeline(
  request: WorkbenchRunRequest,
): Promise<WorkbenchRunResult> {
  return invoke<WorkbenchRunResult>('rvc_run_pipeline', { request })
}

export async function cancelRvcPipeline(runId?: string): Promise<number> {
  return invoke<number>('rvc_cancel_pipeline', { runId: runId ?? null })
}

export async function checkDiskSpace(
  outputDir: string,
  totalDurationSec: number,
  audioSpec: AudioSpecConfig,
  mode: RvcProcessMode,
  itemCount: number,
): Promise<DiskSpaceInfo> {
  return invoke<DiskSpaceInfo>('rvc_check_disk_space', {
    outputDir,
    totalDurationSec,
    audioSpec,
    mode,
    itemCount,
  })
}

export async function prepareAudioPreview(
  filePath: string,
  audioTrackIndex = 0,
): Promise<string> {
  return invoke<string>('rvc_prepare_audio_preview', {
    filePath,
    audioTrackIndex,
  })
}

export async function saveRvcSession(
  snapshot: WorkbenchSessionSnapshot,
): Promise<void> {
  return invoke<void>('rvc_save_session', { snapshot })
}

export async function loadRvcSession(): Promise<WorkbenchSessionSnapshot | null> {
  return invoke<WorkbenchSessionSnapshot | null>('rvc_load_session')
}

export async function clearRvcSession(): Promise<void> {
  return invoke<void>('rvc_clear_session')
}

export async function revealPathInFolder(path: string): Promise<void> {
  return invoke<void>('reveal_in_folder', { path })
}

export async function openPathInSystem(path: string): Promise<void> {
  return invoke<void>('open_file', { path })
}
