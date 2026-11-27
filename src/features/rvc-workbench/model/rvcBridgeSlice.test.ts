import { describe, expect, it } from 'vitest'
import type { BiliSourceItem } from '../types'
import rvcBridgeReducer, {
  consumePendingBiliItems,
  consumePendingLocalPaths,
  enqueueBiliItems,
  enqueueLocalPaths,
  setAutoImportDownloads,
} from './rvcBridgeSlice'

const sampleBiliItem = (key: string): BiliSourceItem => ({
  key,
  bvid: 'BV1test',
  cid: 100,
  page: 1,
  totalPages: 1,
  title: 'Sample',
  partTitle: 'P1',
  displayTitle: 'Sample - P1',
  coverUrl: '',
  durationSec: 60,
  sourceKind: 'video',
  originalIndex: 0,
  canonicalUrl: 'https://www.bilibili.com/video/BV1test',
})

describe('rvcBridgeSlice', () => {
  it('enables autoImportDownloads by default', () => {
    const state = rvcBridgeReducer(undefined, { type: 'init' })
    expect(state.autoImportDownloads).toBe(true)
    expect(state.pendingLocalPaths).toEqual([])
    expect(state.pendingBiliItems).toEqual([])
  })

  it('toggles autoImportDownloads', () => {
    let state = rvcBridgeReducer(undefined, setAutoImportDownloads(false))
    expect(state.autoImportDownloads).toBe(false)
    state = rvcBridgeReducer(state, setAutoImportDownloads(true))
    expect(state.autoImportDownloads).toBe(true)
  })

  it('deduplicates local paths case-insensitively and ignores empty paths', () => {
    let state = rvcBridgeReducer(
      undefined,
      enqueueLocalPaths(['E:\\Audio\\Clip1.m4a', '', 'e:\\audio\\clip1.m4a']),
    )
    expect(state.pendingLocalPaths).toEqual(['E:\\Audio\\Clip1.m4a'])

    state = rvcBridgeReducer(
      state,
      enqueueLocalPaths(['E:\\Audio\\Clip1.m4a', 'E:\\Audio\\Clip2.mp4']),
    )
    expect(state.pendingLocalPaths).toEqual([
      'E:\\Audio\\Clip1.m4a',
      'E:\\Audio\\Clip2.mp4',
    ])

    state = rvcBridgeReducer(state, consumePendingLocalPaths())
    expect(state.pendingLocalPaths).toEqual([])
  })

  it('deduplicates Bilibili items by key and clears on consume', () => {
    let state = rvcBridgeReducer(
      undefined,
      enqueueBiliItems([
        sampleBiliItem('BV1test:100'),
        sampleBiliItem('BV1test:100'),
      ]),
    )
    expect(state.pendingBiliItems).toHaveLength(1)

    state = rvcBridgeReducer(
      state,
      enqueueBiliItems([
        sampleBiliItem('BV1test:100'),
        sampleBiliItem('BV1test:200'),
      ]),
    )
    expect(state.pendingBiliItems.map((i) => i.key)).toEqual([
      'BV1test:100',
      'BV1test:200',
    ])

    state = rvcBridgeReducer(state, consumePendingBiliItems())
    expect(state.pendingBiliItems).toEqual([])
  })
})
