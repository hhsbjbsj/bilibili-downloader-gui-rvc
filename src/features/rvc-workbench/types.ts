/**
 * TypeScript models mirroring the Rust `rvc::models` DTOs for the RVC Audio Material Workbench.
 */

export interface AudioTrackInfo {
  streamIndex: number
  audioIndex: number
  codecName: string
  sampleRate: number | null
  channels: number | null
  channelLayout: string | null
  bitRate: number | null
  durationSec: number | null
  language: string | null
  title: string | null
}

export interface MediaProbeResult {
  path: string
  fileName: string
  containerFormat: string
  fileSizeBytes: number
  durationSec: number
  hasVideo: boolean
  hasAudio: boolean
  audioTracks: AudioTrackInfo[]
  primaryAudioCodec: string | null
  sampleRate: number | null
  channels: number | null
  error?: string | null
}

export type BiliSourceKind =
  | 'video'
  | 'multiPart'
  | 'collection'
  | 'series'
  | 'upSpace'
  | 'bangumi'

export interface BiliSourceItem {
  key: string
  bvid: string
  cid: number
  epId?: number | null
  page: number
  totalPages: number
  title: string
  partTitle: string
  displayTitle: string
  coverUrl: string
  durationSec: number
  sourceKind: BiliSourceKind
  collectionTitle?: string | null
  author?: string | null
  originalIndex: number
  canonicalUrl: string
}

export interface BiliParseError {
  input: string
  message: string
}

export interface BiliBatchParseResult {
  items: BiliSourceItem[]
  skippedDuplicates: number
  errors: BiliParseError[]
}

export type SampleFormatCodec = 'pcm_s16le' | 'pcm_s24le' | 'pcm_f32le'

export interface AudioSpecConfig {
  outputFormat: 'wav'
  sampleFmt: SampleFormatCodec
  sampleRate: number
  channels: 1 | 2
  normalizeLoudness: boolean
  denoise: boolean
  removeSilence: boolean
  fadeInOut: boolean
  fadeDurationMs: number
  interClipSilenceMs: number
}

export type RvcProcessMode =
  | 'downloadAudioOnly'
  | 'extractLocalAudio'
  | 'mergeExisting'
  | 'oneClickFull'

export type ManifestFormat = 'none' | 'json' | 'csv' | 'both'

export interface RetentionPolicy {
  keepOriginalDownloads: boolean
  keepNormalizedWavs: boolean
  keepOnlyMerged: boolean
  exportManifest: ManifestFormat
}

export type MaterialSourceType = 'bilibili' | 'localVideo' | 'localAudio'

export type MaterialStatus =
  | 'pending'
  | 'parsing'
  | 'downloading'
  | 'converting'
  | 'merging'
  | 'completed'
  | 'failed'
  | 'cancelled'

export type FailedItemPolicy = 'askBeforeMerge' | 'skipFailed'

export interface WorkbenchItem {
  id: string
  title: string
  sourceType: MaterialSourceType
  sourceLabel: string
  localPath?: string | null
  bvid?: string | null
  cid?: number | null
  epId?: number | null
  page?: number | null
  sourceUrl?: string | null
  coverUrl?: string | null
  originalIndex: number
  selected: boolean
  durationSec: number
  format: string
  sampleRate?: number | null
  channels?: number | null
  audioTracks: AudioTrackInfo[]
  selectedAudioTrack: number
  hasAudio: boolean
  status: MaterialStatus
  progress: number
  error?: string | null
  normalizedPath?: string | null
  extractedPath?: string | null
}

export interface WorkbenchRunRequest {
  runId: string
  mode: RvcProcessMode
  items: WorkbenchItem[]
  audioSpec: AudioSpecConfig
  retention: RetentionPolicy
  outputDir: string
  outputFilename: string
  downloadConcurrency: number
  convertConcurrency: number
  failedItemPolicy: FailedItemPolicy
}

export interface OutputVerificationResult {
  path: string
  exists: boolean
  readable: boolean
  fileSizeBytes: number
  containerFormat: string
  codecName: string
  sampleRate: number
  channels: number
  expectedDurationSec: number
  actualDurationSec: number
  durationDeltaSec: number
  valid: boolean
  warning?: string | null
}

export interface ManifestEntry {
  order: number
  id: string
  title: string
  sourceType: MaterialSourceType
  sourceRef: string
  startSec: number
  endSec: number
  durationSec: number
  startTimecode: string
  endTimecode: string
  sampleRate: number
  channels: number
  originalFormat: string
}

export interface FailedItemSummary {
  id: string
  title: string
  stage: string
  error: string
}

export interface WorkbenchRunResult {
  runId: string
  status: 'completed' | 'awaiting_merge_decision' | 'cancelled' | 'failed'
  totalItems: number
  succeededItems: number
  failedItems: FailedItemSummary[]
  mergedOutputPath?: string | null
  verification?: OutputVerificationResult | null
  exportedFiles: string[]
  manifestPaths: string[]
  manifestEntries: ManifestEntry[]
  preparedItems: WorkbenchItem[]
}

export interface DiskSpaceInfo {
  path: string
  availableBytes: number
  estimatedRequiredBytes: number
  estimatedWavBytes: number
  sufficient: boolean
  exceedsStandardWav4gb: boolean
}

export interface WorkbenchSessionSnapshot {
  items: WorkbenchItem[]
  mode: RvcProcessMode
  audioSpec: AudioSpecConfig
  retention: RetentionPolicy
  outputDir: string
  outputFilename: string
  downloadConcurrency: number
  convertConcurrency: number
  wasRunning: boolean
  updatedAt: string
}

export interface ItemUpdateEvent {
  runId: string
  itemId: string
  status: MaterialStatus
  progress: number
  localPath?: string | null
  normalizedPath?: string | null
  extractedPath?: string | null
  durationSec?: number | null
  format?: string | null
  sampleRate?: number | null
  channels?: number | null
  error?: string | null
}

export interface RunProgressEvent {
  runId: string
  stage: string
  overallProgress: number
  completedCount: number
  totalCount: number
  message: string
}

export interface WorkbenchLogEvent {
  runId: string
  timestamp: string
  level: 'info' | 'warn' | 'error'
  message: string
}

export type SortMode = 'natural' | 'name' | 'original'

export const DEFAULT_AUDIO_SPEC: AudioSpecConfig = {
  outputFormat: 'wav',
  sampleFmt: 'pcm_s16le',
  sampleRate: 48000,
  channels: 1,
  normalizeLoudness: false,
  denoise: false,
  removeSilence: false,
  fadeInOut: false,
  fadeDurationMs: 50,
  interClipSilenceMs: 0,
}

export const DEFAULT_RETENTION: RetentionPolicy = {
  keepOriginalDownloads: true,
  keepNormalizedWavs: false,
  keepOnlyMerged: false,
  exportManifest: 'json',
}

export const STANDARD_SAMPLE_RATES = [
  16000, 22050, 32000, 40000, 44100, 48000,
] as const

export interface RvcPreset {
  id: 'rvc32k' | 'rvc40k' | 'rvc48k'
  label: string
  sampleRate: number
  channels: 1
  sampleFmt: 'pcm_s16le'
}

export const RVC_PRESETS: readonly RvcPreset[] = [
  {
    id: 'rvc32k',
    label: 'RVC 32k',
    sampleRate: 32000,
    channels: 1,
    sampleFmt: 'pcm_s16le',
  },
  {
    id: 'rvc40k',
    label: 'RVC 40k',
    sampleRate: 40000,
    channels: 1,
    sampleFmt: 'pcm_s16le',
  },
  {
    id: 'rvc48k',
    label: 'RVC 48k',
    sampleRate: 48000,
    channels: 1,
    sampleFmt: 'pcm_s16le',
  },
]

export const SUPPORTED_LOCAL_EXTENSIONS = [
  'mp4',
  'mkv',
  'avi',
  'mov',
  'flv',
  'webm',
  'wav',
  'mp3',
  'm4a',
  'aac',
  'flac',
  'ogg',
  'opus',
]
