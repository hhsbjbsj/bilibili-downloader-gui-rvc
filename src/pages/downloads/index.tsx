import { useAppDispatch, useSelector } from '@/app/store'
import { enqueueLocalPaths } from '@/features/rvc-workbench/model/rvcBridgeSlice'
import { QueueSection, type SectionKey } from '@/pages/downloads/QueueSection'
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/shared/animate-ui/radix/tooltip'
import { PageTemplate } from '@/shared/layout'
import {
  cancelAllDownloads,
  clearFinishedQueueItems,
  selectQueuePartRows,
  selectQueueSummary,
  type QueuePartRow as QueuePartRowModel,
} from '@/shared/queue'
import { Button } from '@/shared/ui/button'
import { toast } from '@/shared/ui/toast'
import { AudioLines, Download } from 'lucide-react'
import { useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

/**
 * Downloads page content (issue #691): renders the queue's drain state as
 * a FLAT part list split into three sections — Downloading / Queued /
 * Finished (done·cancelled·error) — each in drain order. Enqueue clicks
 * are not grouped: the replace semantics already spread one video's parts
 * across sessions, and the post-MVP part-reorder feature needs part
 * granularity. Each row carries its own cancel and stage detail. The
 * toolbar offers cancel-all and a manual clear of settled parts (which
 * also clears their progress entries — the old queue-wiping role of
 * clearQueue).
 */
export function DownloadsContent() {
  const { t } = useTranslation()
  const dispatch = useAppDispatch()
  const navigate = useNavigate()
  const rows = useSelector(selectQueuePartRows)
  const summary = useSelector(selectQueueSummary)

  const doneOutputPaths = useMemo(
    () =>
      rows
        .filter((r) => r.status === 'done' && Boolean(r.item.outputPath))
        .map((r) => r.item.outputPath!),
    [rows],
  )

  const handleImportAllToWorkbench = () => {
    if (doneOutputPaths.length === 0) return
    dispatch(enqueueLocalPaths(doneOutputPaths))
    toast.success(
      t('rvc.handoff.sentToWorkbench', { count: doneOutputPaths.length }),
    )
    navigate('/rvc-workbench')
  }

  // Section split (verification decision): downloading (incl. the brief
  // cancelling window — still in flight until the backend confirms),
  // queued, and settled (done/cancelled/error). Rows keep their drain
  // order within a section. Each section renders as a QueueSection card
  // (rounded container, tinted by its unambiguous tone — settled stays
  // neutral because it mixes done/error/cancelled).
  const sections = useMemo(() => {
    const downloading: QueuePartRowModel[] = []
    const queued: QueuePartRowModel[] = []
    const settled: QueuePartRowModel[] = []
    for (const row of rows) {
      if (row.status === 'running' || row.status === 'cancelling') {
        downloading.push(row)
      } else if (row.status === 'pending') {
        queued.push(row)
      } else {
        settled.push(row)
      }
    }
    return (
      [
        { key: 'section_downloading', rows: downloading },
        { key: 'section_queued', rows: queued },
        { key: 'section_finished', rows: settled },
      ] satisfies { key: SectionKey; rows: QueuePartRowModel[] }[]
    ).filter((section) => section.rows.length > 0)
  }, [rows])

  const hasSettled = rows.some((r) =>
    ['done', 'cancelled', 'error'].includes(r.status),
  )

  const handleCancelAll = () => {
    dispatch(cancelAllDownloads())
  }

  const handleClearFinished = () => {
    dispatch(clearFinishedQueueItems())
  }

  return (
    <PageTemplate
      title={t('queue.title')}
      description={t('queue.description')}
      bodyScroll
      actions={
        <div className="flex items-center gap-2">
          {doneOutputPaths.length > 0 && (
            <Button
              variant="outline"
              size="sm"
              onClick={handleImportAllToWorkbench}
              className="h-7 gap-1.5 rounded-full px-2.5 text-xs"
            >
              <AudioLines className="size-3.5" />
              {t('rvc.handoff.importAllToWorkbench', {
                count: doneOutputPaths.length,
              })}
            </Button>
          )}
          <TooltipProvider delayDuration={300}>
            <Tooltip>
              <TooltipTrigger asChild>
                {/*
                  A span wrapper is required: a disabled button gets
                  pointer-events: none and hover never reaches it.
                  onFocus blur: entering /downloads sometimes focuses this
                  first focusable element and Radix opened the tooltip
                  with no cursor near it (verification feedback) — blur
                  keeps the tooltip hover-only.
                */}
                <span onFocus={(e) => e.currentTarget.blur()}>
                  {/* Ghost: destructive/secondary utilities — an outline
                      button read as a primary action and pulled the eye
                      (verification feedback); anyone NOT using them should
                      look past these. */}
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={handleCancelAll}
                    disabled={!summary.hasActive || summary.isMerging}
                    // Why: the ghost Button base already draws a 3px
                    // ring-ring/50 focus ring (src/components/ui/button.tsx);
                    // this class only recolors it to the accent-following
                    // brand token (2026-10-21 accent rollout) — same for the
                    // clear-finished button below.
                    className="text-muted-foreground hover:text-destructive focus-visible:ring-brand-strong/35 h-7 px-2 text-xs"
                  >
                    {t('downloadStatus.cancel_all')}
                  </Button>
                </span>
              </TooltipTrigger>
              {/*
                @why: cancel during the ffmpeg merge stage races the child
                  process (same rationale as the isMerging guard inherited
                  from the old status bar; full doc in the queue summary's
                  isMerging field).
              */}
              {summary.isMerging && (
                <TooltipContent side="bottom">
                  {t('downloadStatus.cancel_all_disabled_merging')}
                </TooltipContent>
              )}
            </Tooltip>
          </TooltipProvider>
          <Button
            variant="ghost"
            size="sm"
            onClick={handleClearFinished}
            disabled={!hasSettled}
            className="text-muted-foreground hover:text-destructive focus-visible:ring-brand-strong/35 h-7 px-2 text-xs"
          >
            {t('queue.clear_finished')}
          </Button>
        </div>
      }
    >
      {rows.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 py-12 text-center">
          <div className="bg-brand/10 flex size-14 items-center justify-center rounded-full">
            <Download className="text-brand-strong size-6" />
          </div>
          <p className="text-muted-foreground max-w-sm text-sm whitespace-pre-line">
            {t('queue.empty')}
          </p>
        </div>
      ) : (
        <div className="space-y-4 py-3">
          {sections.map((section) => (
            <QueueSection
              key={section.key}
              sectionKey={section.key}
              rows={section.rows}
            />
          ))}
        </div>
      )}
    </PageTemplate>
  )
}

export default DownloadsContent
