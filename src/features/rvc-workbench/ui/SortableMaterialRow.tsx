/**
 * Draggable Material Design 3 queue row representing a single Bilibili or local material.
 */

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/shared/lib/utils'
import { useSortable } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import {
  AlertCircle,
  CheckCircle2,
  CheckSquare,
  FileAudio,
  Film,
  Globe,
  GripVertical,
  Loader2,
  Play,
  RefreshCw,
  Square,
  Trash2,
  XCircle,
} from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { formatDurationSec } from '../lib/sortAndFormat'
import type { MaterialStatus, WorkbenchItem } from '../types'

interface SortableMaterialRowProps {
  item: WorkbenchItem
  index: number
  isRunning: boolean
  isPreviewing: boolean
  onToggleSelect: (id: string) => void
  onRemove: (id: string) => void
  onPreview: (item: WorkbenchItem) => void
  onRetry: (id: string) => void
  onSelectTrack: (itemId: string, trackIndex: number) => void
}

function statusMeta(
  status: MaterialStatus,
  t: (k: string) => string,
): { label: string; className: string; spin?: boolean } {
  switch (status) {
    case 'parsing':
      return {
        label: t('rvc.status.parsing'),
        className:
          'bg-sky-500/12 text-sky-700 dark:text-sky-300 border-sky-500/25',
        spin: true,
      }
    case 'downloading':
      return {
        label: t('rvc.status.downloading'),
        className:
          'bg-blue-500/12 text-blue-700 dark:text-blue-300 border-blue-500/25',
        spin: true,
      }
    case 'converting':
      return {
        label: t('rvc.status.converting'),
        className:
          'bg-indigo-500/12 text-indigo-700 dark:text-indigo-300 border-indigo-500/25',
        spin: true,
      }
    case 'merging':
      return {
        label: t('rvc.status.merging'),
        className:
          'bg-violet-500/12 text-violet-700 dark:text-violet-300 border-violet-500/25',
        spin: true,
      }
    case 'completed':
      return {
        label: t('rvc.status.completed'),
        className:
          'bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 border-emerald-500/25',
      }
    case 'failed':
      return {
        label: t('rvc.status.failed'),
        className: 'bg-destructive/12 text-destructive border-destructive/25',
      }
    case 'cancelled':
      return {
        label: t('rvc.status.cancelled'),
        className: 'bg-muted text-muted-foreground border-border',
      }
    default:
      return {
        label: t('rvc.status.pending'),
        className: 'bg-muted/70 text-muted-foreground border-border',
      }
  }
}

export function SortableMaterialRow({
  item,
  index,
  isRunning,
  isPreviewing,
  onToggleSelect,
  onRemove,
  onPreview,
  onRetry,
  onSelectTrack,
}: SortableMaterialRowProps) {
  const { t } = useTranslation()
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: item.id, disabled: isRunning })

  const style = {
    transform: CSS.Transform.toString(transform),
    transition,
  }

  const st = statusMeta(item.status, t)
  const canPreview = Boolean(
    item.normalizedPath || item.extractedPath || item.localPath,
  )
  const showProgressBar =
    item.status === 'downloading' ||
    item.status === 'converting' ||
    item.status === 'merging'

  const SourceIcon =
    item.sourceType === 'bilibili'
      ? Globe
      : item.sourceType === 'localVideo'
        ? Film
        : FileAudio

  return (
    <div
      ref={setNodeRef}
      style={style}
      className={cn(
        'group rounded-2xl border px-3 py-2.5 transition-all',
        isDragging
          ? 'border-primary/50 bg-accent/60 z-20 shadow-lg'
          : isPreviewing
            ? 'border-primary/40 bg-accent/40'
            : 'border-border/80 bg-card/80 hover:border-border hover:bg-accent/25',
        !item.selected && 'opacity-65',
      )}
    >
      <div className="flex items-center gap-2.5">
        {/* Drag handle */}
        <button
          type="button"
          {...attributes}
          {...listeners}
          disabled={isRunning}
          aria-label={t('rvc.queue.dragHandle')}
          className="text-muted-foreground hover:text-foreground cursor-grab active:cursor-grabbing disabled:cursor-not-allowed disabled:opacity-40"
        >
          <GripVertical className="size-4" />
        </button>

        {/* Sequence index */}
        <span className="text-muted-foreground w-7 shrink-0 text-center text-xs font-medium tabular-nums">
          #{index + 1}
        </span>

        {/* Selection checkbox */}
        <button
          type="button"
          onClick={() => onToggleSelect(item.id)}
          disabled={isRunning}
          aria-label={t('rvc.queue.toggleSelect')}
          className="text-muted-foreground hover:text-foreground shrink-0 disabled:opacity-50"
        >
          {item.selected ? (
            <CheckSquare className="text-primary size-4" />
          ) : (
            <Square className="size-4" />
          )}
        </button>

        {/* Title & metadata */}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <p className="truncate text-sm font-medium" title={item.title}>
              {item.title}
            </p>
            <Badge
              variant="outline"
              className={cn(
                'ml-auto shrink-0 rounded-full px-2 py-0 text-[11px] font-normal',
                st.className,
              )}
            >
              {st.spin && <Loader2 className="mr-1 size-3 animate-spin" />}
              {item.status === 'completed' && (
                <CheckCircle2 className="mr-1 size-3" />
              )}
              {item.status === 'failed' && <XCircle className="mr-1 size-3" />}
              {st.label}
              {showProgressBar && item.progress > 0
                ? ` ${Math.round(item.progress)}%`
                : ''}
            </Badge>
          </div>

          <div className="text-muted-foreground mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs">
            <span className="inline-flex items-center gap-1">
              <SourceIcon className="size-3" />
              {item.sourceLabel}
            </span>
            <span className="tabular-nums">
              {formatDurationSec(item.durationSec)}
            </span>
            {item.format && (
              <span className="bg-muted/80 rounded-md px-1.5 py-0 text-[11px]">
                {item.format}
              </span>
            )}
            {item.sampleRate ? (
              <span className="tabular-nums">
                {(item.sampleRate / 1000).toFixed(
                  item.sampleRate % 1000 === 0 ? 0 : 1,
                )}{' '}
                kHz
              </span>
            ) : null}
            {item.channels ? (
              <span>
                {item.channels === 1
                  ? t('rvc.spec.mono')
                  : item.channels === 2
                    ? t('rvc.spec.stereo')
                    : `${item.channels} ch`}
              </span>
            ) : null}

            {/* Multi-audio-track selector */}
            {item.audioTracks.length > 1 && (
              <label className="inline-flex items-center gap-1">
                <span>{t('rvc.queue.track')}:</span>
                <select
                  aria-label={t('rvc.queue.track')}
                  disabled={isRunning}
                  value={item.selectedAudioTrack}
                  onChange={(e) =>
                    onSelectTrack(item.id, Number(e.target.value))
                  }
                  className="bg-background border-input h-5 rounded-md border px-1 text-[11px]"
                >
                  {item.audioTracks.map((tr) => (
                    <option key={tr.audioIndex} value={tr.audioIndex}>
                      #{tr.audioIndex + 1} {tr.codecName}
                      {tr.language ? ` (${tr.language})` : ''}
                      {tr.title ? ` - ${tr.title}` : ''}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>

          {showProgressBar && (
            <div className="bg-primary/15 mt-2 h-1.5 w-full overflow-hidden rounded-full">
              <div
                className="bg-primary h-full rounded-full transition-[width] duration-300"
                style={{
                  width: `${Math.max(4, Math.min(100, item.progress))}%`,
                }}
              />
            </div>
          )}

          {(!item.hasAudio || item.error) && (
            <div className="text-destructive mt-1.5 flex items-start gap-1.5 text-xs">
              <AlertCircle className="mt-0.5 size-3.5 shrink-0" />
              <span className="break-all">
                {item.error || t('rvc.error.noAudioTrack')}
              </span>
            </div>
          )}
        </div>

        {/* Row actions */}
        <div className="flex shrink-0 items-center gap-1">
          <Button
            size="icon"
            variant="ghost"
            className="size-7 rounded-full"
            disabled={!canPreview}
            title={
              canPreview
                ? t('rvc.queue.preview')
                : t('rvc.toast.previewNeedsDownload')
            }
            aria-label={t('rvc.queue.preview')}
            onClick={() => onPreview(item)}
          >
            <Play className="size-3.5" />
          </Button>
          {item.status === 'failed' && !isRunning && (
            <Button
              size="icon"
              variant="ghost"
              className="size-7 rounded-full text-amber-600 hover:text-amber-700"
              title={t('rvc.queue.retryItem')}
              aria-label={t('rvc.queue.retryItem')}
              onClick={() => onRetry(item.id)}
            >
              <RefreshCw className="size-3.5" />
            </Button>
          )}
          <Button
            size="icon"
            variant="ghost"
            className="text-muted-foreground hover:text-destructive size-7 rounded-full"
            disabled={isRunning}
            title={t('rvc.queue.removeItem')}
            aria-label={t('rvc.queue.removeItem')}
            onClick={() => onRemove(item.id)}
          >
            <Trash2 className="size-3.5" />
          </Button>
        </div>
      </div>
    </div>
  )
}
