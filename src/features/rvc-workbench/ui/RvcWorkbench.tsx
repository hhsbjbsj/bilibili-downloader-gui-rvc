/**
 * Main Material Design 3 workspace for the RVC Audio Material Workbench.
 *
 * Layout:
 * - Left: Shared app navigation sidebar (provided by PageLayoutShell)
 * - Center: Material import area (Bilibili batch links + local files/folder/dropzone)
 *           + draggable, sortable, multi-selectable queue + inline audio preview bar
 * - Right: RvcConfigPanel (modes, RVC 32k/40k/48k presets, audio specs, retention, disk check)
 * - Bottom: Pinned status bar (overall progress, estimated duration/size, Start/Cancel,
 *           Open Output Folder, and Copyable Logs drawer)
 */

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/shared/lib/utils'
import { Textarea } from '@/shared/ui/textarea'
import '@/styles/md3-workbench.css'
import {
  DndContext,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core'
import { restrictToVerticalAxis } from '@dnd-kit/modifiers'
import {
  SortableContext,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable'
import {
  ArrowDownAZ,
  ArrowUpDown,
  CheckCircle2,
  FilePlus2,
  FolderOpen,
  FolderPlus,
  Link2,
  Loader2,
  Play,
  RefreshCw,
  RotateCcw,
  ScrollText,
  Square,
  Trash2,
  Upload,
} from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { useRvcWorkbench } from '../hooks/useRvcWorkbench'
import { formatBytes, formatDurationSec } from '../lib/sortAndFormat'
import { AudioPreviewBar } from './AudioPreviewBar'
import { BiliImportDialog } from './BiliImportDialog'
import { FailureDecisionDialog } from './FailureDecisionDialog'
import { LogDrawerDialog } from './LogDrawerDialog'
import { RvcConfigPanel } from './RvcConfigPanel'
import { SortableMaterialRow } from './SortableMaterialRow'

export function RvcWorkbench() {
  const { t } = useTranslation()
  const wb = useRvcWorkbench()

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  )

  const handleDragEnd = (event: DragEndEvent) => {
    const { active, over } = event
    if (over && active.id !== over.id) {
      wb.handleReorder(String(active.id), String(over.id))
    }
  }

  const allSelected =
    wb.items.length > 0 && wb.items.every((item) => item.selected)

  return (
    <div className="md3-workbench flex min-h-0 flex-1 flex-col gap-3 py-3">
      {/* Crash recovery notice banner */}
      {wb.recoveryAvailable && (
        <div className="md3-card-elevated flex flex-wrap items-center justify-between gap-2 border-amber-500/30 bg-amber-500/10 px-4 py-2.5 text-xs">
          <div className="flex items-center gap-2 font-medium text-amber-800 dark:text-amber-300">
            <RotateCcw className="size-4 shrink-0" />
            <span>{t('rvc.recovery.banner')}</span>
          </div>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="ghost"
              className="h-7 rounded-full text-xs"
              onClick={() => wb.setRecoveryAvailable(false)}
            >
              {t('rvc.recovery.dismiss')}
            </Button>
            <Button
              size="sm"
              className="h-7 rounded-full text-xs"
              onClick={wb.handleStartProcessing}
            >
              {t('rvc.recovery.resume')}
            </Button>
          </div>
        </div>
      )}

      {/* Main 2-column workspace (Center queue + Right config rail)
          Uses min-[680px]:flex-row so the default 980x640 window renders side-by-side
          without vertically squashing the material queue. */}
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto min-[680px]:flex-row min-[680px]:overflow-hidden">
        {/* Center Column: Import + Draggable Queue */}
        <div className="flex min-h-[320px] min-w-0 flex-1 flex-col gap-2.5 min-[680px]:min-h-0">
          {/* Import Card */}
          <section
            className={cn(
              'md3-card shrink-0 p-3',
              wb.isDragHover && 'border-primary ring-primary/30 ring-2',
            )}
          >
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <h2 className="flex items-center gap-1.5 text-sm font-semibold">
                <Link2 className="size-4" />
                {t('rvc.import.title')}
              </h2>
              <div className="flex flex-wrap items-center gap-1.5">
                <label className="text-muted-foreground mr-1 flex cursor-pointer items-center gap-1.5 text-[11px]">
                  <Switch
                    checked={wb.autoImportDownloads}
                    onCheckedChange={wb.handleToggleAutoImport}
                  />
                  <span>{t('rvc.handoff.autoImportShort')}</span>
                </label>
                <Button
                  size="sm"
                  variant="outline"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.isRunning || wb.isProbingLocal}
                  onClick={wb.handlePickLocalFiles}
                >
                  {wb.isProbingLocal ? (
                    <Loader2 className="mr-1.5 size-3.5 animate-spin" />
                  ) : (
                    <FilePlus2 className="mr-1.5 size-3.5" />
                  )}
                  {t('rvc.import.addFiles')}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.isRunning || wb.isProbingLocal}
                  onClick={wb.handlePickLocalFolder}
                >
                  <FolderPlus className="mr-1.5 size-3.5" />
                  {t('rvc.import.addFolder')}
                </Button>
              </div>
            </div>

            <div className="flex flex-col gap-2 sm:flex-row">
              <Textarea
                rows={2}
                disabled={wb.isRunning || wb.isParsingBili}
                value={wb.biliInputText}
                onChange={(e) => wb.setBiliInputText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                    e.preventDefault()
                    void wb.handleParseBilibili()
                  }
                }}
                placeholder={t('rvc.import.biliPlaceholder')}
                className="min-h-[52px] flex-1 resize-none rounded-2xl text-xs"
              />
              <div className="flex shrink-0 flex-row items-center justify-between gap-2 sm:flex-col sm:items-end sm:justify-between">
                <Button
                  size="sm"
                  className="h-8 rounded-full px-3.5 text-xs"
                  disabled={
                    wb.isRunning || wb.isParsingBili || !wb.biliInputText.trim()
                  }
                  onClick={wb.handleParseBilibili}
                >
                  {wb.isParsingBili && (
                    <Loader2 className="mr-1.5 size-3.5 animate-spin" />
                  )}
                  {t('rvc.import.parseBili')}
                </Button>
                <label className="text-muted-foreground flex items-center gap-1.5 text-[11px]">
                  <Switch
                    disabled={wb.isRunning}
                    checked={wb.expandCollection}
                    onCheckedChange={wb.setExpandCollection}
                  />
                  <span>{t('rvc.import.expandCollection')}</span>
                </label>
              </div>
            </div>
          </section>

          {/* Inline Audio Preview Player */}
          <AudioPreviewBar
            preview={wb.preview}
            onClose={wb.handleClosePreview}
          />

          {/* Queue Card */}
          <section className="md3-card flex min-h-[220px] flex-1 flex-col overflow-hidden p-3 min-[680px]:min-h-0">
            {/* Queue Toolbar */}
            <div className="mb-3 flex shrink-0 flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-semibold">
                  {t('rvc.queue.title')}
                </h2>
                <Badge variant="secondary" className="rounded-full text-xs">
                  {wb.selectedItems.length} / {wb.items.length}
                </Badge>
              </div>

              <div className="flex flex-wrap items-center gap-1">
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.items.length === 0 || wb.isRunning}
                  onClick={() => wb.handleSelectAll(!allSelected)}
                >
                  {allSelected
                    ? t('rvc.queue.deselectAll')
                    : t('rvc.queue.selectAll')}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.items.length < 2 || wb.isRunning}
                  onClick={() => wb.handleSort('natural')}
                  title={t('rvc.queue.sortNaturalTip')}
                >
                  <ArrowUpDown className="mr-1 size-3" />
                  {t('rvc.queue.sortNatural')}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.items.length < 2 || wb.isRunning}
                  onClick={() => wb.handleSort('name')}
                >
                  <ArrowDownAZ className="mr-1 size-3" />
                  {t('rvc.queue.sortName')}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.items.length < 2 || wb.isRunning}
                  onClick={() => wb.handleSort('original')}
                >
                  {t('rvc.queue.sortOriginal')}
                </Button>
                {wb.failedItems.length > 0 && !wb.isRunning && (
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-7 rounded-full border-amber-500/40 px-2.5 text-xs text-amber-700 dark:text-amber-300"
                    onClick={wb.handleRetryFailed}
                  >
                    <RefreshCw className="mr-1 size-3" />
                    {t('rvc.queue.retryFailed', {
                      count: wb.failedItems.length,
                    })}
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="ghost"
                  className="text-destructive hover:text-destructive h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.selectedItems.length === 0 || wb.isRunning}
                  onClick={wb.handleRemoveSelected}
                >
                  <Trash2 className="mr-1 size-3" />
                  {t('rvc.queue.deleteSelected')}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-7 rounded-full px-2.5 text-xs"
                  disabled={wb.items.length === 0 || wb.isRunning}
                  onClick={wb.handleClearQueue}
                >
                  {t('rvc.queue.clearAll')}
                </Button>
              </div>
            </div>

            {/* Draggable Queue List or Empty Dropzone */}
            {wb.items.length === 0 ? (
              <div className="border-border/70 flex flex-1 flex-col items-center justify-center rounded-2xl border-2 border-dashed p-6 text-center">
                <Upload className="text-muted-foreground mb-2.5 size-8" />
                <p className="text-sm font-medium">
                  {t('rvc.queue.emptyTitle')}
                </p>
                <p className="text-muted-foreground mt-1 max-w-md text-xs">
                  {t('rvc.queue.emptyDesc')}
                </p>
              </div>
            ) : (
              <div className="min-h-0 flex-1 overflow-y-auto pr-1">
                <DndContext
                  sensors={sensors}
                  collisionDetection={closestCenter}
                  modifiers={[restrictToVerticalAxis]}
                  onDragEnd={handleDragEnd}
                >
                  <SortableContext
                    items={wb.items.map((i) => i.id)}
                    strategy={verticalListSortingStrategy}
                  >
                    <div className="space-y-2">
                      {wb.items.map((item, idx) => (
                        <SortableMaterialRow
                          key={item.id}
                          item={item}
                          index={idx}
                          isRunning={wb.isRunning}
                          isPreviewing={wb.preview?.itemId === item.id}
                          onToggleSelect={wb.handleToggleSelect}
                          onRemove={wb.handleRemoveItem}
                          onPreview={wb.handlePreviewItem}
                          onRetry={wb.handleRetrySingleItem}
                          onSelectTrack={wb.handleSelectAudioTrack}
                        />
                      ))}
                    </div>
                  </SortableContext>
                </DndContext>
              </div>
            )}

            {/* Verification Summary Banner on Completion */}
            {wb.lastResult?.verification && (
              <div className="mt-3 flex shrink-0 flex-wrap items-center justify-between gap-2 rounded-2xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-xs">
                <div className="flex items-center gap-2 text-emerald-800 dark:text-emerald-300">
                  <CheckCircle2 className="size-4 shrink-0" />
                  <span>
                    {t('rvc.verify.summary', {
                      duration: formatDurationSec(
                        wb.lastResult.verification.actualDurationSec,
                      ),
                      sampleRate: wb.lastResult.verification.sampleRate,
                      channels:
                        wb.lastResult.verification.channels === 1
                          ? t('rvc.spec.mono')
                          : t('rvc.spec.stereo'),
                      size: formatBytes(
                        wb.lastResult.verification.fileSizeBytes,
                      ),
                    })}
                  </span>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  className="h-7 rounded-full text-xs"
                  onClick={wb.handleOpenOutputFolder}
                >
                  <FolderOpen className="mr-1.5 size-3.5" />
                  {t('rvc.actions.openOutputDir')}
                </Button>
              </div>
            )}
          </section>
        </div>

        {/* Right Column: Configuration Side Rail */}
        <RvcConfigPanel
          mode={wb.mode}
          onModeChange={wb.setMode}
          audioSpec={wb.audioSpec}
          onAudioSpecChange={wb.setAudioSpec}
          retention={wb.retention}
          onRetentionChange={wb.setRetention}
          outputDir={wb.outputDir}
          onChooseOutputDir={wb.handleChooseOutputDir}
          outputFilename={wb.outputFilename}
          onOutputFilenameChange={wb.setOutputFilename}
          downloadConcurrency={wb.downloadConcurrency}
          onDownloadConcurrencyChange={wb.setDownloadConcurrency}
          convertConcurrency={wb.convertConcurrency}
          onConvertConcurrencyChange={wb.setConvertConcurrency}
          diskInfo={wb.diskInfo}
          disabled={wb.isRunning}
        />
      </div>

      {/* Bottom Pinned Status & Action Bar */}
      <footer className="md3-card-elevated flex shrink-0 flex-wrap items-center gap-3 px-4 py-3">
        <div className="min-w-[200px] flex-1">
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="truncate font-medium">
              {wb.runProgress?.message || t('rvc.footer.ready')}
            </span>
            <span className="text-muted-foreground shrink-0 tabular-nums">
              {t('rvc.footer.estimatedDuration')}:{' '}
              {formatDurationSec(wb.estimatedDurationSec)}
              {wb.mode === 'oneClickFull' || wb.mode === 'mergeExisting'
                ? ` · ~${formatBytes(wb.estimatedWavSizeBytes)}`
                : ''}
            </span>
          </div>
          <div className="bg-primary/15 mt-1.5 h-2 w-full overflow-hidden rounded-full">
            <div
              className="bg-primary h-full rounded-full transition-[width] duration-300"
              style={{
                width: `${wb.runProgress?.overallProgress ?? 0}%`,
              }}
            />
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button
            size="sm"
            variant="outline"
            className="h-9 rounded-full px-3 text-xs"
            onClick={() => wb.setLogDialogOpen(true)}
          >
            <ScrollText className="mr-1.5 size-3.5" />
            {t('rvc.actions.logs')}
            {wb.errorLogCount > 0 && (
              <Badge
                variant="destructive"
                className="ml-1.5 rounded-full px-1.5 py-0 text-[10px]"
              >
                {wb.errorLogCount}
              </Badge>
            )}
          </Button>

          {wb.lastResult && !wb.isRunning && (
            <Button
              size="sm"
              variant="outline"
              className="h-9 rounded-full px-3 text-xs"
              onClick={wb.handleOpenOutputFolder}
            >
              <FolderOpen className="mr-1.5 size-3.5" />
              {t('rvc.actions.openOutputDir')}
            </Button>
          )}

          {wb.isRunning ? (
            <Button
              size="sm"
              variant="destructive"
              className="h-9 rounded-full px-4 text-xs"
              onClick={wb.handleCancelRun}
            >
              <Square className="mr-1.5 size-3.5" />
              {t('rvc.actions.cancel')}
            </Button>
          ) : (
            <Button
              size="sm"
              className="h-9 rounded-full px-5 text-xs font-medium"
              disabled={wb.selectedItems.length === 0 || !wb.outputDir}
              title={
                wb.selectedItems.length === 0
                  ? t('rvc.toast.noSelectedItems')
                  : !wb.outputDir
                    ? t('rvc.toast.chooseOutputDirFirst')
                    : undefined
              }
              onClick={wb.handleStartProcessing}
            >
              <Play className="mr-1.5 size-3.5" />
              {t('rvc.actions.start')}
            </Button>
          )}
        </div>
      </footer>

      {/* Modals */}
      <BiliImportDialog
        result={wb.biliParseDialogResult}
        onClose={() => wb.setBiliParseDialogResult(null)}
        onConfirm={wb.handleConfirmBiliImport}
      />
      <FailureDecisionDialog
        result={wb.pendingFailureResult}
        onRetryFailed={wb.handleDecisionRetryFailed}
        onSkipAndMerge={wb.handleDecisionSkipAndMerge}
        onCancel={wb.handleDecisionCancelMerge}
      />
      <LogDrawerDialog
        open={wb.logDialogOpen}
        onOpenChange={wb.setLogDialogOpen}
        logs={wb.logs}
        onCopy={wb.handleCopyLogs}
        onClear={wb.handleClearLogs}
      />
    </div>
  )
}
