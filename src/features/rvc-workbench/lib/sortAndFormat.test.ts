import { describe, expect, it } from 'vitest'
import { DEFAULT_AUDIO_SPEC, type WorkbenchItem } from '../types'
import {
  estimateTotalDurationSec,
  estimateWavBytes,
  formatBytes,
  formatDurationSec,
  naturalCompare,
  sortWorkbenchItems,
} from './sortAndFormat'

function makeItem(
  title: string,
  originalIndex: number,
  durationSec = 10,
): WorkbenchItem {
  return {
    id: `id-${originalIndex}`,
    title,
    sourceType: 'localAudio',
    sourceLabel: '本地音频',
    originalIndex,
    selected: true,
    durationSec,
    format: 'wav',
    audioTracks: [],
    selectedAudioTrack: 0,
    hasAudio: true,
    status: 'pending',
    progress: 0,
  }
}

describe('rvc sortAndFormat', () => {
  it('sorts Chinese episode numbers naturally (第1期, 第2期, 第3期, 第10期)', () => {
    const raw = ['第10期', '第2期', '第1期', '第3期', '第20期', '第11期']
    const sorted = [...raw].sort(naturalCompare)
    expect(sorted).toEqual([
      '第1期',
      '第2期',
      '第3期',
      '第10期',
      '第11期',
      '第20期',
    ])
  })

  it('sorts workbench items by natural, name, and original order', () => {
    const items = [
      makeItem('第10期', 0),
      makeItem('第2期', 1),
      makeItem('第1期', 2),
    ]
    expect(sortWorkbenchItems(items, 'natural').map((i) => i.title)).toEqual([
      '第1期',
      '第2期',
      '第10期',
    ])
    expect(sortWorkbenchItems(items, 'original').map((i) => i.title)).toEqual([
      '第10期',
      '第2期',
      '第1期',
    ])
  })

  it('estimates total duration including inter-clip silence only between selected clips', () => {
    const items = [
      makeItem('a', 0, 10),
      makeItem('b', 1, 20),
      { ...makeItem('c', 2, 30), selected: false },
    ]
    expect(estimateTotalDurationSec(items, 0)).toBe(30)
    expect(estimateTotalDurationSec(items, 500)).toBe(30.5)
  })

  it('estimates WAV bytes accurately for 48kHz 16-bit mono', () => {
    expect(estimateWavBytes(10, DEFAULT_AUDIO_SPEC)).toBe(960_000)
    expect(estimateWavBytes(10, { ...DEFAULT_AUDIO_SPEC, channels: 2 })).toBe(
      1_920_000,
    )
  })

  it('formats durations and bytes cleanly', () => {
    expect(formatDurationSec(0)).toBe('00:00')
    expect(formatDurationSec(65)).toBe('01:05')
    expect(formatDurationSec(3661)).toBe('01:01:01')
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(1024 * 1024)).toBe('1.0 MB')
  })
})
