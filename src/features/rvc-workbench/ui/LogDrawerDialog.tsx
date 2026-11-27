/**
 * Real-time copyable log dialog for inspecting RVC pipeline events and errors.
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
import { Copy, Trash2 } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import type { WorkbenchLogEvent } from '../types'

interface LogDrawerDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  logs: WorkbenchLogEvent[]
  onCopy: () => void
  onClear: () => void
}

export function LogDrawerDialog({
  open,
  onOpenChange,
  logs,
  onCopy,
  onClear,
}: LogDrawerDialogProps) {
  const { t } = useTranslation()

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[80vh] max-w-2xl flex-col rounded-3xl">
        <DialogHeader>
          <DialogTitle>{t('rvc.logs.title')}</DialogTitle>
          <DialogDescription>{t('rvc.logs.description')}</DialogDescription>
        </DialogHeader>

        <ScrollArea className="bg-muted/40 min-h-60 flex-1 rounded-2xl border p-3 font-mono text-xs">
          {logs.length === 0 ? (
            <p className="text-muted-foreground py-8 text-center font-sans text-sm">
              {t('rvc.logs.empty')}
            </p>
          ) : (
            <div className="space-y-1.5">
              {logs.map((entry, idx) => (
                <div
                  key={`${entry.timestamp}-${idx}`}
                  className={
                    entry.level === 'error'
                      ? 'text-destructive break-all'
                      : entry.level === 'warn'
                        ? 'break-all text-amber-600 dark:text-amber-400'
                        : 'text-foreground/90 break-all'
                  }
                >
                  <span className="text-muted-foreground mr-2">
                    [{entry.timestamp}]
                  </span>
                  <span className="mr-2 font-semibold uppercase">
                    [{entry.level}]
                  </span>
                  <span>{entry.message}</span>
                </div>
              ))}
            </div>
          )}
        </ScrollArea>

        <DialogFooter className="gap-2">
          <Button
            variant="ghost"
            className="rounded-full"
            onClick={onClear}
            disabled={logs.length === 0}
          >
            <Trash2 className="mr-1.5 size-4" />
            {t('rvc.logs.clear')}
          </Button>
          <Button
            variant="outline"
            className="rounded-full"
            onClick={onCopy}
            disabled={logs.length === 0}
          >
            <Copy className="mr-1.5 size-4" />
            {t('rvc.logs.copy')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
