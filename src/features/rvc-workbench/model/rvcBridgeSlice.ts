/**
 * Redux bridge connecting URL Fetch (/search) and Downloads (/downloads)
 * seamlessly with the RVC Audio Material Workbench (/rvc-workbench).
 *
 * Because PersistentPageLayout lazy-mounts /rvc-workbench on first visit,
 * queuing pending items in Redux guarantees completed downloads and sent
 * Bilibili parts are never lost even before the workbench page is opened.
 */

import { createSlice, type PayloadAction } from '@reduxjs/toolkit'
import type { BiliSourceItem } from '../types'

export interface RvcBridgeState {
  /** Automatically import completed downloads from /search & /downloads into RVC Workbench. */
  autoImportDownloads: boolean
  /** Completed local file paths waiting to be probed & added by RvcWorkbench. */
  pendingLocalPaths: string[]
  /** Bilibili parts sent directly from /search to RvcWorkbench. */
  pendingBiliItems: BiliSourceItem[]
}

const initialState: RvcBridgeState = {
  autoImportDownloads: true,
  pendingLocalPaths: [],
  pendingBiliItems: [],
}

export const rvcBridgeSlice = createSlice({
  name: 'rvcBridge',
  initialState,
  reducers: {
    setAutoImportDownloads: (state, action: PayloadAction<boolean>) => {
      state.autoImportDownloads = action.payload
    },
    enqueueLocalPaths: (state, action: PayloadAction<string[]>) => {
      const existing = new Set(
        state.pendingLocalPaths.map((p) => p.toLowerCase()),
      )
      for (const path of action.payload) {
        if (!path || existing.has(path.toLowerCase())) continue
        existing.add(path.toLowerCase())
        state.pendingLocalPaths.push(path)
      }
    },
    enqueueBiliItems: (state, action: PayloadAction<BiliSourceItem[]>) => {
      const existing = new Set(state.pendingBiliItems.map((i) => i.key))
      for (const item of action.payload) {
        if (existing.has(item.key)) continue
        existing.add(item.key)
        state.pendingBiliItems.push(item)
      }
    },
    consumePendingLocalPaths: (state) => {
      state.pendingLocalPaths = []
    },
    consumePendingBiliItems: (state) => {
      state.pendingBiliItems = []
    },
  },
})

export const {
  setAutoImportDownloads,
  enqueueLocalPaths,
  enqueueBiliItems,
  consumePendingLocalPaths,
  consumePendingBiliItems,
} = rvcBridgeSlice.actions

export default rvcBridgeSlice.reducer
