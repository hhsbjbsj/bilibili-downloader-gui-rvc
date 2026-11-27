/**
 * Pre-merge failure decision modal.
 *
 * Enforces the safety requirement: failed items are NEVER silently omitted before merging.
 * Users explicitly choose whether to retry failed items, skip them and merge successful ones,
 * or cancel the merge.
 */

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
import { AlertTriangle, RefreshCw, SkipForward } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import type { WorkbenchRunResult } from '../types'

interface FailureDecisionDialogProps {
  result: WorkbenchRunResult | null
  onRetryFailed: () => void
  onSkipAndMerge: () => void
  onCancel: () => void
}

export function FailureDecisionDialog({
  result,
  onRetryFailed,
  onSkipAndMerge,
  onCancel,
}: FailureDecisionDialogProps) {
  const { t } = useTranslation()

  return (
    <Dialog open={result !== null} onOpenChange={(open) => !open && onCancel()}>
      <DialogContent className="max-w-lg rounded-3xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <AlertTriangle className="size-5 text-amber-500" />
            {t('rvc.failureDialog.title')}
          </DialogTitle>
          <DialogDescription>
            {t('rvc.failureDialog.description', {
              failed: result?.failedItems.length ?? 0,
              succeeded: result?.succeededItems ?? 0,
            })}
          </DialogDescription>
        </DialogHeader>

        <ScrollArea className="max-h-56 rounded-2xl border p-3">
          <div className="space-y-2">
            {result?.failedItems.map((item) => (
              <div
                key={item.id}
                className="bg-destructive/5 border-destructive/20 rounded-xl border p-2.5 text-xs"
              >
                <p className="font-medium">{item.title}</p>
                <p className="text-destructive mt-0.5 break-all">
                  {item.error}
                </p>
              </div>
            ))}
          </div>
        </ScrollArea>

        <DialogFooter className="flex-col gap-2 sm:flex-row">
          <Button variant="ghost" className="rounded-full" onClick={onCancel}>
            {t('rvc.failureDialog.cancelMerge')}
          </Button>
          <Button
            variant="outline"
            className="rounded-full"
            onClick={onRetryFailed}
          >
            <RefreshCw className="mr-1.5 size-4" />
            {t('rvc.failureDialog.retryFailed')}
          </Button>
          <Button
            className="rounded-full"
            disabled={(result?.succeededItems ?? 0) === 0}
            onClick={onSkipAndMerge}
          >
            <SkipForward className="mr-1.5 size-4" />
            {t('rvc.failureDialog.skipAndMerge')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
