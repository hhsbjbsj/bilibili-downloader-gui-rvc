/**
 * Natural numeric sorting, duration/size formatting, and WAV byte estimation utilities.
 */

import type { AudioSpecConfig, SortMode, WorkbenchItem } from '../types'

const TOKEN_RE = /(\d+|\D+)/g

/**
 * Natural numeric comparator so "第1期", "第2期", "第3期", "第10期"
 * sort in human numeric order instead of lexicographic ("第1期", "第10期", "第2期").
 */
export function naturalCompare(a: string, b: string): number {
  const aParts = a.match(TOKEN_RE) ?? []
  const bParts = b.match(TOKEN_RE) ?? []
  const len = Math.min(aParts.length, bParts.length)

  for (let i = 0; i < len; i++) {
    const ap = aParts[i]
    const bp = bParts[i]
    const aIsNum = /^\d+$/.test(ap)
    const bIsNum = /^\d+$/.test(bp)

    if (aIsNum && bIsNum) {
      const aTrim = ap.replace(/^0+/, '') || '0'
      const bTrim = bp.replace(/^0+/, '') || '0'
      if (aTrim.length !== bTrim.length) {
        return aTrim.length - bTrim.length
      }
      if (aTrim !== bTrim) {
        return aTrim < bTrim ? -1 : 1
      }
      if (ap.length !== bp.length) {
        return ap.length - bp.length
      }
    } else {
      const cmp = ap.localeCompare(bp, 'zh-Hans-CN', { sensitivity: 'base' })
      if (cmp !== 0) return cmp
    }
  }

  return aParts.length - bParts.length
}

/**
 * Returns a new sorted copy of `items` using the chosen ordering strategy.
 */
export function sortWorkbenchItems(
  items: readonly WorkbenchItem[],
  mode: SortMode,
): WorkbenchItem[] {
  const copy = [...items]
  switch (mode) {
    case 'natural':
      return copy.sort((a, b) => naturalCompare(a.title, b.title))
    case 'name':
      return copy.sort((a, b) => a.title.localeCompare(b.title, 'zh-Hans-CN'))
    case 'original':
      return copy.sort((a, b) => a.originalIndex - b.originalIndex)
  }
}

/**
 * Formats seconds as `MM:SS` or `HH:MM:SS`.
 */
export function formatDurationSec(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '00:00'
  const total = Math.round(seconds)
  const hrs = Math.floor(total / 3600)
  const mins = Math.floor((total % 3600) / 60)
  const secs = total % 60
  if (hrs > 0) {
    return `${String(hrs).padStart(2, '0')}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
  }
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
}

/**
 * Formats a byte count into human-readable units (KB / MB / GB).
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let val = bytes
  let idx = 0
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024
    idx++
  }
  return `${val >= 100 || idx === 0 ? Math.round(val) : val.toFixed(1)} ${units[idx]}`
}

/**
 * Estimates total merged audio duration (including optional inter-clip silence).
 */
export function estimateTotalDurationSec(
  items: readonly WorkbenchItem[],
  interClipSilenceMs: number,
): number {
  const selected = items.filter((i) => i.selected)
  if (selected.length === 0) return 0
  const base = selected.reduce(
    (sum, item) =>
      sum +
      (Number.isFinite(item.durationSec) ? Math.max(0, item.durationSec) : 0),
    0,
  )
  const gaps =
    selected.length > 1 && interClipSilenceMs > 0
      ? ((selected.length - 1) * interClipSilenceMs) / 1000
      : 0
  return base + gaps
}

/**
 * Estimates uncompressed WAV output byte size for the given duration and audio spec.
 */
export function estimateWavBytes(
  durationSec: number,
  spec: AudioSpecConfig,
): number {
  const bytesPerSample =
    spec.sampleFmt === 'pcm_s24le' ? 3 : spec.sampleFmt === 'pcm_f32le' ? 4 : 2
  return Math.ceil(
    Math.max(0, durationSec) * spec.sampleRate * spec.channels * bytesPerSample,
  )
}
