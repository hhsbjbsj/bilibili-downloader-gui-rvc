/**
 * Core state & event hook for the RVC Audio Material Workbench.
 *
 * Manages:
 * - Mixed material queue (Bilibili + local videos + local audio)
 * - Bilibili batch parsing + duplicate detection
 * - Local file picker, folder scanner, and OS drag-and-drop import
 * - Drag reordering, natural/name/original sorting, batch select/delete, retry failed
 * - Real-time Tauri progress & log streaming
 * - Pre-merge failure decision modal flow (never silently omitting failed items)
 * - In-app audio preview via allowlisted `rvc-audio://` protocol
 * - Disk space estimation & 4 GiB WAV warning
 * - Crash-safe session persistence & abnormal-exit task recovery
 */

import { useAppDispatch, useSelector } from '@/app/store'
import { toast } from '@/shared/ui/toast'
import { arrayMove } from '@dnd-kit/sortable'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router'
import {
  cancelRvcPipeline,
  checkDiskSpace,
  getDefaultOutputDir,
  loadRvcSession,
  openPathInSystem,
  parseBilibiliBatch,
  prepareAudioPreview,
  probeLocalFiles,
  revealPathInFolder,
  runRvcPipeline,
  saveRvcSession,
  scanLocalFolder,
} from '../api/rvcApi'
import {
  estimateTotalDurationSec,
  estimateWavBytes,
  sortWorkbenchItems,
} from '../lib/sortAndFormat'
import {
  consumePendingBiliItems,
  consumePendingLocalPaths,
  setAutoImportDownloads,
} from '../model/rvcBridgeSlice'
import {
  DEFAULT_AUDIO_SPEC,
  DEFAULT_RETENTION,
  SUPPORTED_LOCAL_EXTENSIONS,
  type AudioSpecConfig,
  type BiliBatchParseResult,
  type BiliSourceItem,
  type DiskSpaceInfo,
  type FailedItemPolicy,
  type ItemUpdateEvent,
  type MediaProbeResult,
  type RetentionPolicy,
  type RunProgressEvent,
  type RvcProcessMode,
  type SortMode,
  type WorkbenchItem,
  type WorkbenchLogEvent,
  type WorkbenchRunResult,
} from '../types'

function createId(prefix: string): string {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
}

function probeToWorkbenchItem(
  probe: MediaProbeResult,
  originalIndex: number,
  t: (k: string) => string,
): WorkbenchItem {
  const isVideo = probe.hasVideo
  const stem = probe.fileName.replace(/\.[^.]+$/, '') || probe.fileName
  return {
    id: createId('local'),
    title: stem,
    sourceType: isVideo ? 'localVideo' : 'localAudio',
    sourceLabel: isVideo
      ? t('rvc.source.localVideo')
      : t('rvc.source.localAudio'),
    localPath: probe.path,
    originalIndex,
    selected: probe.hasAudio && !probe.error,
    durationSec: probe.durationSec,
    format: probe.primaryAudioCodec
      ? `${probe.containerFormat} (${probe.primaryAudioCodec})`
      : probe.containerFormat,
    sampleRate: probe.sampleRate,
    channels: probe.channels,
    audioTracks: probe.audioTracks,
    selectedAudioTrack: 0,
    hasAudio: probe.hasAudio,
    status: probe.error ? 'failed' : 'pending',
    progress: 0,
    error:
      probe.error === 'ERR::RVC_NO_AUDIO_TRACK'
        ? t('rvc.error.noAudioTrack')
        : (probe.error ?? null),
  }
}

function biliToWorkbenchItem(
  item: BiliSourceItem,
  originalIndex: number,
): WorkbenchItem {
  const sourceLabel =
    item.totalPages > 1 ? `B站 ${item.bvid} P${item.page}` : `B站 ${item.bvid}`
  return {
    id: createId('bili'),
    title: item.displayTitle,
    sourceType: 'bilibili',
    sourceLabel,
    localPath: null,
    bvid: item.bvid,
    cid: item.cid,
    epId: item.epId ?? null,
    page: item.page,
    sourceUrl: item.canonicalUrl,
    coverUrl: item.coverUrl,
    originalIndex,
    selected: true,
    durationSec: item.durationSec,
    format: 'DASH 独立音轨',
    sampleRate: null,
    channels: null,
    audioTracks: [],
    selectedAudioTrack: 0,
    hasAudio: true,
    status: 'pending',
    progress: 0,
    error: null,
  }
}

export interface PreviewState {
  itemId: string
  title: string
  url: string
  loading: boolean
}

export function useRvcWorkbench() {
  const { t } = useTranslation()
  const dispatch = useAppDispatch()
  const location = useLocation()
  const pathnameRef = useRef(location.pathname)
  pathnameRef.current = location.pathname

  const settingsOutputPath = useSelector((state) => state.settings.dlOutputPath)
  const pendingLocalPaths = useSelector(
    (state) => state.rvcBridge?.pendingLocalPaths ?? [],
  )
  const pendingBiliItems = useSelector(
    (state) => state.rvcBridge?.pendingBiliItems ?? [],
  )
  const autoImportDownloads = useSelector(
    (state) => state.rvcBridge?.autoImportDownloads ?? true,
  )

  const [items, setItems] = useState<WorkbenchItem[]>([])
  const [mode, setMode] = useState<RvcProcessMode>('oneClickFull')
  const [audioSpec, setAudioSpec] =
    useState<AudioSpecConfig>(DEFAULT_AUDIO_SPEC)
  const [retention, setRetention] = useState<RetentionPolicy>(DEFAULT_RETENTION)
  const [outputDir, setOutputDir] = useState<string>('')
  const [outputFilename, setOutputFilename] =
    useState<string>('rvc_dataset.wav')
  const [downloadConcurrency, setDownloadConcurrency] = useState<number>(3)
  const [convertConcurrency, setConvertConcurrency] = useState<number>(2)

  // Import state
  const [biliInputText, setBiliInputText] = useState<string>('')
  const [expandCollection, setExpandCollection] = useState<boolean>(false)
  const [isParsingBili, setIsParsingBili] = useState<boolean>(false)
  const [isProbingLocal, setIsProbingLocal] = useState<boolean>(false)
  const [biliParseDialogResult, setBiliParseDialogResult] =
    useState<BiliBatchParseResult | null>(null)
  const [isDragHover, setIsDragHover] = useState<boolean>(false)

  // Execution state
  const [activeRunId, setActiveRunId] = useState<string | null>(null)
  const [runProgress, setRunProgress] = useState<RunProgressEvent | null>(null)
  const [lastResult, setLastResult] = useState<WorkbenchRunResult | null>(null)
  const [pendingFailureResult, setPendingFailureResult] =
    useState<WorkbenchRunResult | null>(null)
  const [logs, setLogs] = useState<WorkbenchLogEvent[]>([])
  const [logDialogOpen, setLogDialogOpen] = useState<boolean>(false)
  const [recoveryAvailable, setRecoveryAvailable] = useState<boolean>(false)
  const [diskInfo, setDiskInfo] = useState<DiskSpaceInfo | null>(null)
  const [preview, setPreview] = useState<PreviewState | null>(null)

  const sessionLoadedRef = useRef(false)
  const isRunning = activeRunId !== null

  // Default output directory from app settings or OS Downloads dir so Start is never stuck disabled
  useEffect(() => {
    if (outputDir) return
    if (settingsOutputPath) {
      setOutputDir(settingsOutputPath)
      return
    }
    let cancelled = false
    getDefaultOutputDir()
      .then((dir) => {
        if (!cancelled && dir) setOutputDir((curr) => curr || dir)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [outputDir, settingsOutputPath])

  // Load persisted session on first mount (crash recovery)
  useEffect(() => {
    let cancelled = false
    loadRvcSession()
      .then((snap) => {
        if (cancelled) return
        sessionLoadedRef.current = true
        if (!snap) return
        if (snap.items.length > 0) {
          // Merge restored session items with any items that already arrived via
          // rvcBridge during first mount so newly sent/downloaded items are never lost.
          setItems((prev) => {
            if (prev.length === 0) return snap.items
            const existingPaths = new Set(
              snap.items
                .map((i) => i.localPath?.toLowerCase())
                .filter((p): p is string => Boolean(p)),
            )
            const existingBili = new Set(
              snap.items
                .filter((i) => i.sourceType === 'bilibili' && i.bvid)
                .map((i) => `${i.bvid}:${i.cid ?? 0}`),
            )
            const merged = [...snap.items]
            for (const item of prev) {
              if (
                item.localPath &&
                existingPaths.has(item.localPath.toLowerCase())
              ) {
                continue
              }
              if (
                item.sourceType === 'bilibili' &&
                item.bvid &&
                existingBili.has(`${item.bvid}:${item.cid ?? 0}`)
              ) {
                continue
              }
              merged.push({ ...item, originalIndex: merged.length })
            }
            return merged
          })
        }
        setMode(snap.mode)
        setAudioSpec({ ...DEFAULT_AUDIO_SPEC, ...snap.audioSpec })
        setRetention({ ...DEFAULT_RETENTION, ...snap.retention })
        if (snap.outputDir) setOutputDir(snap.outputDir)
        if (snap.outputFilename) setOutputFilename(snap.outputFilename)
        if (snap.downloadConcurrency) {
          setDownloadConcurrency(snap.downloadConcurrency)
        }
        if (snap.convertConcurrency) {
          setConvertConcurrency(snap.convertConcurrency)
        }
        if (snap.wasRunning && snap.items.length > 0) {
          setRecoveryAvailable(true)
        }
      })
      .catch(() => {
        sessionLoadedRef.current = true
      })
    return () => {
      cancelled = true
    }
  }, [])

  // Persist session snapshot (debounced) whenever queue or config changes
  useEffect(() => {
    if (!sessionLoadedRef.current) return
    const timer = window.setTimeout(() => {
      saveRvcSession({
        items,
        mode,
        audioSpec,
        retention,
        outputDir,
        outputFilename,
        downloadConcurrency,
        convertConcurrency,
        wasRunning: isRunning,
        updatedAt: new Date().toISOString(),
      }).catch(() => {})
    }, 450)
    return () => window.clearTimeout(timer)
  }, [
    items,
    mode,
    audioSpec,
    retention,
    outputDir,
    outputFilename,
    downloadConcurrency,
    convertConcurrency,
    isRunning,
  ])

  // Subscribe to backend progress & log events
  useEffect(() => {
    let unlistenItem: (() => void) | undefined
    let unlistenRun: (() => void) | undefined
    let unlistenLog: (() => void) | undefined

    listen<ItemUpdateEvent>('rvc://item-update', (event) => {
      const p = event.payload
      setItems((prev) =>
        prev.map((item) => {
          if (item.id !== p.itemId) return item
          return {
            ...item,
            status: p.status,
            progress: p.progress,
            localPath: p.localPath ?? item.localPath,
            normalizedPath: p.normalizedPath ?? item.normalizedPath,
            extractedPath: p.extractedPath ?? item.extractedPath,
            durationSec: p.durationSec ?? item.durationSec,
            format: p.format ?? item.format,
            sampleRate: p.sampleRate ?? item.sampleRate,
            channels: p.channels ?? item.channels,
            error: p.error !== undefined ? p.error : item.error,
          }
        }),
      )
    }).then((fn) => {
      unlistenItem = fn
    })

    listen<RunProgressEvent>('rvc://run-progress', (event) => {
      setRunProgress(event.payload)
    }).then((fn) => {
      unlistenRun = fn
    })

    listen<WorkbenchLogEvent>('rvc://log', (event) => {
      setLogs((prev) => [...prev.slice(-499), event.payload])
    }).then((fn) => {
      unlistenLog = fn
    })

    return () => {
      unlistenItem?.()
      unlistenRun?.()
      unlistenLog?.()
    }
  }, [])

  // Derived estimates
  const selectedItems = useMemo(
    () => items.filter((item) => item.selected),
    [items],
  )
  const failedItems = useMemo(
    () => items.filter((item) => item.status === 'failed'),
    [items],
  )
  const estimatedDurationSec = useMemo(
    () => estimateTotalDurationSec(items, audioSpec.interClipSilenceMs),
    [items, audioSpec.interClipSilenceMs],
  )
  const estimatedWavSizeBytes = useMemo(
    () => estimateWavBytes(estimatedDurationSec, audioSpec),
    [estimatedDurationSec, audioSpec],
  )

  // Periodically check disk space whenever outputDir / duration / spec changes
  useEffect(() => {
    if (!outputDir) {
      setDiskInfo(null)
      return
    }
    let cancelled = false
    const timer = window.setTimeout(() => {
      checkDiskSpace(
        outputDir,
        estimatedDurationSec,
        audioSpec,
        mode,
        selectedItems.length,
      )
        .then((info) => {
          if (!cancelled) setDiskInfo(info)
        })
        .catch(() => {})
    }, 300)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [outputDir, estimatedDurationSec, audioSpec, mode, selectedItems.length])

  // Import local file paths with duplicate skipping & FFprobe metadata inspection
  const importLocalPaths = useCallback(
    async (rawPaths: string[]) => {
      if (rawPaths.length === 0) return
      setIsProbingLocal(true)
      try {
        const probed = await probeLocalFiles(rawPaths)
        let addedCount = 0
        let duplicateCount = 0
        let noAudioCount = 0

        setItems((prev) => {
          const existingPaths = new Set(
            prev
              .map((i) => i.localPath?.toLowerCase())
              .filter((p): p is string => Boolean(p)),
          )
          const next = [...prev]
          for (const p of probed) {
            if (existingPaths.has(p.path.toLowerCase())) {
              duplicateCount++
              continue
            }
            existingPaths.add(p.path.toLowerCase())
            if (!p.hasAudio) noAudioCount++
            next.push(probeToWorkbenchItem(p, next.length, t))
            addedCount++
          }
          return next
        })

        if (addedCount > 0) {
          toast.success(
            t('rvc.toast.localAdded', {
              count: addedCount,
            }),
          )
        }
        if (duplicateCount > 0) {
          toast.info(
            t('rvc.toast.duplicatesSkipped', { count: duplicateCount }),
          )
        }
        if (noAudioCount > 0) {
          toast.warning(t('rvc.toast.noAudioDetected', { count: noAudioCount }))
        }
      } catch (err) {
        toast.error(String(err))
      } finally {
        setIsProbingLocal(false)
      }
    },
    [t],
  )

  // Listen for native Tauri drag-and-drop ONLY while /rvc-workbench is the active page
  useEffect(() => {
    let unlisten: (() => void) | undefined
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          if (pathnameRef.current !== '/rvc-workbench') {
            setIsDragHover(false)
            return
          }
          if (event.payload.type === 'enter' || event.payload.type === 'over') {
            setIsDragHover(true)
          } else if (event.payload.type === 'leave') {
            setIsDragHover(false)
          } else if (event.payload.type === 'drop') {
            setIsDragHover(false)
            if (isRunning) return
            const dropped = event.payload.paths
            if (dropped.length > 0) {
              // Handle both dropped files and dropped folders
              const runDrop = async () => {
                const filePaths: string[] = []
                for (const p of dropped) {
                  const ext = p.split('.').pop()?.toLowerCase() ?? ''
                  if (SUPPORTED_LOCAL_EXTENSIONS.includes(ext)) {
                    filePaths.push(p)
                  } else {
                    try {
                      const scanned = await scanLocalFolder(p, true)
                      if (scanned.length > 0) {
                        filePaths.push(...scanned.map((s) => s.path))
                      } else {
                        // Might still be a media file with uncommon extension; probe via FFprobe
                        filePaths.push(p)
                      }
                    } catch {
                      filePaths.push(p)
                    }
                  }
                }
                if (filePaths.length > 0) {
                  await importLocalPaths(filePaths)
                }
              }
              void runDrop()
            }
          }
        })
        .then((fn) => {
          unlisten = fn
        })
        .catch(() => {})
    } catch {
      // Non-Tauri test environments
    }
    return () => {
      unlisten?.()
    }
  }, [importLocalPaths, isRunning])

  // Auto-consume completed downloads & sent files arriving via Redux rvcBridge
  useEffect(() => {
    if (pendingLocalPaths.length === 0) return
    const batch = [...pendingLocalPaths]
    dispatch(consumePendingLocalPaths())
    void importLocalPaths(batch)
  }, [dispatch, importLocalPaths, pendingLocalPaths])

  // Auto-consume Bilibili parts sent directly from URL Fetch (/search)
  useEffect(() => {
    if (pendingBiliItems.length === 0) return
    const batch = [...pendingBiliItems]
    dispatch(consumePendingBiliItems())
    setItems((prev) => {
      const existingKeys = new Set(
        prev
          .filter((i) => i.sourceType === 'bilibili' && i.bvid)
          .map((i) => `${i.bvid}:${i.cid ?? 0}`),
      )
      const next = [...prev]
      for (const src of batch) {
        const k = `${src.bvid}:${src.cid}`
        if (existingKeys.has(k)) continue
        existingKeys.add(k)
        next.push(biliToWorkbenchItem(src, next.length))
      }
      return next
    })
  }, [dispatch, pendingBiliItems])

  const handleToggleAutoImport = useCallback(
    (enabled: boolean) => {
      dispatch(setAutoImportDownloads(enabled))
    },
    [dispatch],
  )

  const handlePickLocalFiles = useCallback(async () => {
    const selected = await openDialog({
      multiple: true,
      filters: [
        {
          name: 'Audio & Video',
          extensions: SUPPORTED_LOCAL_EXTENSIONS,
        },
      ],
    })
    if (!selected) return
    const paths = Array.isArray(selected) ? selected : [selected]
    await importLocalPaths(paths)
  }, [importLocalPaths])

  const handlePickLocalFolder = useCallback(async () => {
    const dir = await openDialog({ directory: true, multiple: false })
    if (!dir || typeof dir !== 'string') return
    setIsProbingLocal(true)
    try {
      const probed = await scanLocalFolder(dir, true)
      if (probed.length === 0) {
        toast.info(t('rvc.toast.folderEmpty'))
        return
      }
      let addedCount = 0
      setItems((prev) => {
        const existingPaths = new Set(
          prev
            .map((i) => i.localPath?.toLowerCase())
            .filter((p): p is string => Boolean(p)),
        )
        const next = [...prev]
        for (const p of probed) {
          if (existingPaths.has(p.path.toLowerCase())) continue
          existingPaths.add(p.path.toLowerCase())
          next.push(probeToWorkbenchItem(p, next.length, t))
          addedCount++
        }
        return next
      })
      toast.success(t('rvc.toast.localAdded', { count: addedCount }))
    } catch (err) {
      toast.error(String(err))
    } finally {
      setIsProbingLocal(false)
    }
  }, [t])

  const handleParseBilibili = useCallback(async () => {
    const trimmed = biliInputText.trim()
    if (!trimmed) {
      toast.warning(t('rvc.toast.emptyBiliInput'))
      return
    }
    setIsParsingBili(true)
    try {
      const result = await parseBilibiliBatch(trimmed, expandCollection, 150)
      if (result.items.length === 0 && result.errors.length > 0) {
        toast.error(result.errors[0].message)
      }
      setBiliParseDialogResult(result)
    } catch (err) {
      toast.error(String(err))
    } finally {
      setIsParsingBili(false)
    }
  }, [biliInputText, expandCollection, t])

  const handleConfirmBiliImport = useCallback(
    (chosen: BiliSourceItem[]) => {
      if (chosen.length === 0) {
        setBiliParseDialogResult(null)
        return
      }
      let added = 0
      let dupes = 0
      setItems((prev) => {
        const existingKeys = new Set(
          prev
            .filter((i) => i.sourceType === 'bilibili' && i.bvid)
            .map((i) => `${i.bvid}:${i.cid ?? 0}`),
        )
        const next = [...prev]
        for (const src of chosen) {
          const k = `${src.bvid}:${src.cid}`
          if (existingKeys.has(k)) {
            dupes++
            continue
          }
          existingKeys.add(k)
          next.push(biliToWorkbenchItem(src, next.length))
          added++
        }
        return next
      })
      setBiliParseDialogResult(null)
      setBiliInputText('')
      if (added > 0) {
        toast.success(t('rvc.toast.biliAdded', { count: added }))
      }
      if (dupes > 0) {
        toast.info(t('rvc.toast.duplicatesSkipped', { count: dupes }))
      }
    },
    [t],
  )

  const handleChooseOutputDir = useCallback(async () => {
    const dir = await openDialog({ directory: true, multiple: false })
    if (dir && typeof dir === 'string') {
      setOutputDir(dir)
    }
  }, [])

  // Queue mutations
  const handleReorder = useCallback((activeId: string, overId: string) => {
    if (activeId === overId) return
    setItems((prev) => {
      const oldIdx = prev.findIndex((i) => i.id === activeId)
      const newIdx = prev.findIndex((i) => i.id === overId)
      if (oldIdx < 0 || newIdx < 0) return prev
      return arrayMove(prev, oldIdx, newIdx)
    })
  }, [])

  const handleSort = useCallback((sortMode: SortMode) => {
    setItems((prev) => sortWorkbenchItems(prev, sortMode))
  }, [])

  const handleToggleSelect = useCallback((id: string) => {
    setItems((prev) =>
      prev.map((i) => (i.id === id ? { ...i, selected: !i.selected } : i)),
    )
  }, [])

  const handleSelectAll = useCallback((selected: boolean) => {
    setItems((prev) => prev.map((i) => ({ ...i, selected })))
  }, [])

  const handleRemoveItem = useCallback((id: string) => {
    setItems((prev) => prev.filter((i) => i.id !== id))
    setPreview((curr) => (curr?.itemId === id ? null : curr))
  }, [])

  const handleRemoveSelected = useCallback(() => {
    setItems((prev) => prev.filter((i) => !i.selected))
    setPreview(null)
  }, [])

  const handleClearQueue = useCallback(() => {
    setItems([])
    setLastResult(null)
    setRunProgress(null)
    setPreview(null)
    setRecoveryAvailable(false)
  }, [])

  const handleSelectAudioTrack = useCallback(
    (itemId: string, trackIndex: number) => {
      setItems((prev) =>
        prev.map((i) =>
          i.id === itemId
            ? {
                ...i,
                selectedAudioTrack: trackIndex,
                normalizedPath: null,
              }
            : i,
        ),
      )
    },
    [],
  )

  // Audio preview playback
  const handlePreviewItem = useCallback(
    async (item: WorkbenchItem) => {
      const pathToPlay =
        item.normalizedPath ?? item.extractedPath ?? item.localPath
      if (!pathToPlay) {
        toast.info(t('rvc.toast.previewNeedsDownload'))
        return
      }
      setPreview({
        itemId: item.id,
        title: item.title,
        url: '',
        loading: true,
      })
      try {
        const url = await prepareAudioPreview(
          pathToPlay,
          item.selectedAudioTrack,
        )
        setPreview({
          itemId: item.id,
          title: item.title,
          url,
          loading: false,
        })
      } catch (err) {
        setPreview(null)
        toast.error(String(err))
      }
    },
    [t],
  )

  const handleClosePreview = useCallback(() => {
    setPreview(null)
  }, [])

  // Run pipeline helper
  const executePipeline = useCallback(
    async (
      targetItems: WorkbenchItem[],
      failedItemPolicy: FailedItemPolicy = 'askBeforeMerge',
    ) => {
      if (!outputDir.trim()) {
        toast.warning(t('rvc.toast.chooseOutputDirFirst'))
        return
      }
      const chosen = targetItems.filter((i) => i.selected)
      if (chosen.length === 0) {
        toast.warning(t('rvc.toast.noSelectedItems'))
        return
      }

      const runId = createId('rvc-run')
      setActiveRunId(runId)
      setPendingFailureResult(null)
      setRecoveryAvailable(false)
      setLastResult(null)
      setRunProgress({
        runId,
        stage: 'preparing',
        overallProgress: 2,
        completedCount: 0,
        totalCount: chosen.length,
        message: t('rvc.status.preparing'),
      })

      try {
        const result = await runRvcPipeline({
          runId,
          mode,
          items: targetItems,
          audioSpec,
          retention,
          outputDir,
          outputFilename,
          downloadConcurrency,
          convertConcurrency,
          failedItemPolicy,
        })

        // Sync backend item updates (e.g. cached normalizedPath / localPath / statuses)
        if (result.preparedItems.length > 0) {
          const byId = new Map(result.preparedItems.map((i) => [i.id, i]))
          setItems((prev) => prev.map((i) => byId.get(i.id) ?? i))
        }

        if (result.status === 'awaiting_merge_decision') {
          setPendingFailureResult(result)
          toast.warning(
            t('rvc.toast.awaitingDecision', {
              count: result.failedItems.length,
            }),
          )
        } else if (result.status === 'completed') {
          setLastResult(result)
          toast.success(t('rvc.toast.completed'))
        } else if (result.status === 'cancelled') {
          toast.info(t('rvc.toast.cancelled'))
        } else {
          toast.error(t('rvc.toast.allFailed'))
        }
      } catch (err) {
        toast.error(String(err))
        setLogs((prev) => [
          ...prev,
          {
            runId,
            timestamp: new Date().toLocaleTimeString(),
            level: 'error',
            message: String(err),
          },
        ])
      } finally {
        setActiveRunId(null)
      }
    },
    [
      audioSpec,
      convertConcurrency,
      downloadConcurrency,
      mode,
      outputDir,
      outputFilename,
      retention,
      t,
    ],
  )

  const handleStartProcessing = useCallback(async () => {
    // Reset failed/cancelled statuses on selected items before fresh run
    const resetItems = items.map((i) =>
      i.selected && (i.status === 'failed' || i.status === 'cancelled')
        ? { ...i, status: 'pending' as const, error: null, progress: 0 }
        : i,
    )
    setItems(resetItems)
    await executePipeline(resetItems, 'askBeforeMerge')
  }, [executePipeline, items])

  const handleRetryFailed = useCallback(async () => {
    const failedIds = new Set(
      items.filter((i) => i.status === 'failed').map((i) => i.id),
    )
    if (failedIds.size === 0) return
    const nextItems = items.map((i) =>
      failedIds.has(i.id)
        ? {
            ...i,
            selected: true,
            status: 'pending' as const,
            error: null,
            progress: 0,
          }
        : i,
    )
    setItems(nextItems)
    await executePipeline(nextItems, 'askBeforeMerge')
  }, [executePipeline, items])

  const handleRetrySingleItem = useCallback(
    async (itemId: string) => {
      const nextItems = items.map((i) =>
        i.id === itemId
          ? {
              ...i,
              selected: true,
              status: 'pending' as const,
              error: null,
              progress: 0,
            }
          : { ...i, selected: false },
      )
      setItems((prev) =>
        prev.map((i) =>
          i.id === itemId
            ? { ...i, status: 'pending' as const, error: null, progress: 0 }
            : i,
        ),
      )
      await executePipeline(nextItems, 'askBeforeMerge')
    },
    [executePipeline, items],
  )

  const handleDecisionSkipAndMerge = useCallback(async () => {
    if (!pendingFailureResult) return
    const prepared = pendingFailureResult.preparedItems
    const failedIds = new Set(pendingFailureResult.failedItems.map((f) => f.id))
    const mergedQueue = items.map((item) => {
      const updated = prepared.find((p) => p.id === item.id) ?? item
      if (failedIds.has(item.id)) {
        return { ...updated, selected: false }
      }
      return updated
    })
    setPendingFailureResult(null)
    await executePipeline(mergedQueue, 'skipFailed')
  }, [executePipeline, items, pendingFailureResult])

  const handleDecisionRetryFailed = useCallback(async () => {
    if (!pendingFailureResult) return
    setPendingFailureResult(null)
    await handleRetryFailed()
  }, [handleRetryFailed, pendingFailureResult])

  const handleDecisionCancelMerge = useCallback(() => {
    setPendingFailureResult(null)
    toast.info(t('rvc.toast.mergeCancelled'))
  }, [t])

  const handleCancelRun = useCallback(async () => {
    if (!activeRunId) return
    try {
      await cancelRvcPipeline(activeRunId)
      toast.info(t('rvc.toast.cancelling'))
    } catch (err) {
      toast.error(String(err))
    }
  }, [activeRunId, t])

  const handleOpenOutputFolder = useCallback(async () => {
    const target = lastResult?.mergedOutputPath ?? outputDir
    if (!target) return
    try {
      if (lastResult?.mergedOutputPath) {
        await revealPathInFolder(lastResult.mergedOutputPath)
      } else {
        await openPathInSystem(target)
      }
    } catch {
      try {
        await openPathInSystem(outputDir)
      } catch (err) {
        toast.error(String(err))
      }
    }
  }, [lastResult, outputDir])

  const handleCopyLogs = useCallback(async () => {
    const text = logs
      .map((l) => `[${l.timestamp}] [${l.level.toUpperCase()}] ${l.message}`)
      .join('\n')
    try {
      await navigator.clipboard.writeText(text)
      toast.success(t('rvc.toast.logsCopied'))
    } catch {
      toast.error(t('about.copy_failed'))
    }
  }, [logs, t])

  const handleClearLogs = useCallback(() => {
    setLogs([])
  }, [])

  const errorLogCount = useMemo(
    () => logs.filter((l) => l.level === 'error').length,
    [logs],
  )

  return {
    items,
    selectedItems,
    failedItems,
    mode,
    setMode,
    audioSpec,
    setAudioSpec,
    retention,
    setRetention,
    outputDir,
    setOutputDir,
    outputFilename,
    setOutputFilename,
    downloadConcurrency,
    setDownloadConcurrency,
    convertConcurrency,
    setConvertConcurrency,
    biliInputText,
    setBiliInputText,
    expandCollection,
    setExpandCollection,
    isParsingBili,
    isProbingLocal,
    biliParseDialogResult,
    setBiliParseDialogResult,
    isDragHover,
    isRunning,
    runProgress,
    lastResult,
    pendingFailureResult,
    logs,
    errorLogCount,
    logDialogOpen,
    setLogDialogOpen,
    recoveryAvailable,
    setRecoveryAvailable,
    diskInfo,
    preview,
    autoImportDownloads,
    handleToggleAutoImport,
    estimatedDurationSec,
    estimatedWavSizeBytes,
    handlePickLocalFiles,
    handlePickLocalFolder,
    handleParseBilibili,
    handleConfirmBiliImport,
    handleChooseOutputDir,
    handleReorder,
    handleSort,
    handleToggleSelect,
    handleSelectAll,
    handleRemoveItem,
    handleRemoveSelected,
    handleClearQueue,
    handleSelectAudioTrack,
    handlePreviewItem,
    handleClosePreview,
    handleStartProcessing,
    handleRetryFailed,
    handleRetrySingleItem,
    handleDecisionSkipAndMerge,
    handleDecisionRetryFailed,
    handleDecisionCancelMerge,
    handleCancelRun,
    handleOpenOutputFolder,
    handleCopyLogs,
    handleClearLogs,
  }
}
