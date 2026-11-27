/**
 * Dialog showing parsed Bilibili videos, multi-P parts, collections, series, or UP space items.
 * Lets the user filter, reorder (original / natural numeric / name), batch-select, and add to queue.
 */

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { ScrollArea } from '@/components/ui/scroll-area'
import { AlertCircle, CheckSquare, Square } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { formatDurationSec, naturalCompare } from '../lib/sortAndFormat'
import type { BiliBatchParseResult, BiliSourceItem, SortMode } from '../types'

interface BiliImportDialogProps {
  result: BiliBatchParseResult | null
  onClose: () => void
  onConfirm: (selected: BiliSourceItem[]) => void
}

export function BiliImportDialog({
  result,
  onClose,
  onConfirm,
}: BiliImportDialogProps) {
  const { t } = useTranslation()
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set())
  const [sortMode, setSortMode] = useState<SortMode>('original')

  useEffect(() => {
    if (result) {
      setSelectedKeys(new Set(result.items.map((i) => i.key)))
      setSortMode('original')
    }
  }, [result])

  const sortedItems = useMemo(() => {
    if (!result) return []
    const copy = [...result.items]
    if (sortMode === 'natural') {
      copy.sort((a, b) => naturalCompare(a.displayTitle, b.displayTitle))
    } else if (sortMode === 'name') {
      copy.sort((a, b) =>
        a.displayTitle.localeCompare(b.displayTitle, 'zh-Hans-CN'),
      )
    } else {
      copy.sort((a, b) => a.originalIndex - b.originalIndex)
    }
    return copy
  }, [result, sortMode])

  const toggleItem = (key: string) => {
    setSelectedKeys((prev) => {
      const next = new Set(prev)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })
  }

  const selectAll = () => {
    if (!result) return
    setSelectedKeys(new Set(result.items.map((i) => i.key)))
  }

  const clearSelection = () => {
    setSelectedKeys(new Set())
  }

  const handleAdd = () => {
    const chosen = sortedItems.filter((i) => selectedKeys.has(i.key))
    onConfirm(chosen)
  }

  return (
    <Dialog open={result !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex max-h-[82vh] max-w-2xl flex-col rounded-3xl">
        <DialogHeader>
          <DialogTitle>{t('rvc.biliDialog.title')}</DialogTitle>
          <DialogDescription>
            {t('rvc.biliDialog.summary', {
              count: result?.items.length ?? 0,
              duplicates: result?.skippedDuplicates ?? 0,
            })}
          </DialogDescription>
        </DialogHeader>

        {result && result.errors.length > 0 && (
          <div className="bg-destructive/10 text-destructive border-destructive/20 rounded-2xl border p-3 text-xs">
            <div className="mb-1 flex items-center gap-1.5 font-medium">
              <AlertCircle className="size-3.5" />
              {t('rvc.biliDialog.parseErrors', {
                count: result.errors.length,
              })}
            </div>
            <ul className="max-h-20 list-disc space-y-0.5 overflow-y-auto pl-5">
              {result.errors.map((err, idx) => (
                <li key={idx} className="truncate">
                  {err.input}: {err.message}
                </li>
              ))}
            </ul>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <Button
              size="sm"
              variant="outline"
              className="rounded-full"
              onClick={selectAll}
            >
              {t('rvc.queue.selectAll')}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="rounded-full"
              onClick={clearSelection}
            >
              {t('rvc.queue.deselectAll')}
            </Button>
          </div>
          <div className="flex items-center gap-1 text-xs">
            <span className="text-muted-foreground mr-1">
              {t('rvc.queue.sortBy')}:
            </span>
            {(
              [
                ['original', t('rvc.queue.sortOriginal')],
                ['natural', t('rvc.queue.sortNatural')],
                ['name', t('rvc.queue.sortName')],
              ] as const
            ).map(([m, label]) => (
              <Button
                key={m}
                size="sm"
                variant={sortMode === m ? 'secondary' : 'ghost'}
                className="h-7 rounded-full px-2.5 text-xs"
                onClick={() => setSortMode(m)}
              >
                {label}
              </Button>
            ))}
          </div>
        </div>

        <ScrollArea className="min-h-0 flex-1 rounded-2xl border p-2">
          <div className="space-y-1.5 pr-2">
            {sortedItems.map((item) => {
              const checked = selectedKeys.has(item.key)
              return (
                <button
                  type="button"
                  key={item.key}
                  onClick={() => toggleItem(item.key)}
                  className="hover:bg-accent/60 flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left transition-colors"
                >
                  {checked ? (
                    <CheckSquare className="text-primary size-4 shrink-0" />
                  ) : (
                    <Square className="text-muted-foreground size-4 shrink-0" />
                  )}
                  {item.coverUrl && (
                    <img
                      src={item.coverUrl}
                      alt=""
                      className="h-10 w-16 shrink-0 rounded-lg object-cover"
                      loading="lazy"
                    />
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">
                      {item.displayTitle}
                    </p>
                    <div className="text-muted-foreground mt-0.5 flex flex-wrap items-center gap-1.5 text-xs">
                      <Badge
                        variant="outline"
                        className="rounded-full px-1.5 py-0 text-[10px]"
                      >
                        {item.bvid}
                        {item.totalPages > 1 ? ` · P${item.page}` : ''}
                      </Badge>
                      {item.author && <span>{item.author}</span>}
                      {item.collectionTitle && (
                        <span className="max-w-[160px] truncate">
                          · {item.collectionTitle}
                        </span>
                      )}
                    </div>
                  </div>
                  <span className="text-muted-foreground shrink-0 text-xs tabular-nums">
                    {formatDurationSec(item.durationSec)}
                  </span>
                </button>
              )
            })}
          </div>
        </ScrollArea>

        <DialogFooter className="gap-2">
          <Button variant="ghost" className="rounded-full" onClick={onClose}>
            {t('rvc.actions.cancel')}
          </Button>
          <Button
            className="rounded-full"
            disabled={selectedKeys.size === 0}
            onClick={handleAdd}
          >
            {t('rvc.biliDialog.addSelected', { count: selectedKeys.size })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
