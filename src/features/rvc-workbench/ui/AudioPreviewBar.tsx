/**
 * Compact Material Design 3 inline audio preview bar for auditioning local or downloaded items.
 */

import { Button } from '@/components/ui/button'
import { Loader2, Volume2, X } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import type { PreviewState } from '../hooks/useRvcWorkbench'

interface AudioPreviewBarProps {
  preview: PreviewState | null
  onClose: () => void
}

export function AudioPreviewBar({ preview, onClose }: AudioPreviewBarProps) {
  const { t } = useTranslation()
  if (!preview) return null

  return (
    <div className="md3-card-elevated flex items-center gap-3 px-4 py-2.5">
      <Volume2 className="text-primary size-4 shrink-0" />
      <div className="min-w-0 flex-1">
        <p className="truncate text-xs font-medium">
          {t('rvc.preview.nowPlaying')}: {preview.title}
        </p>
        {preview.loading ? (
          <div className="text-muted-foreground mt-1 flex items-center gap-1.5 text-xs">
            <Loader2 className="size-3.5 animate-spin" />
            <span>{t('rvc.preview.preparing')}</span>
          </div>
        ) : (
          <audio
            key={preview.url}
            src={preview.url}
            controls
            autoPlay
            className="mt-1.5 h-8 w-full"
          />
        )}
      </div>
      <Button
        size="icon"
        variant="ghost"
        className="size-7 shrink-0 rounded-full"
        onClick={onClose}
        aria-label={t('rvc.preview.close')}
      >
        <X className="size-4" />
      </Button>
    </div>
  )
}
