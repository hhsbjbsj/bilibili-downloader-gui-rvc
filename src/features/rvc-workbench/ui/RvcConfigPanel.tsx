/**
 * Right-hand Material Design 3 configuration panel for the RVC Audio Material Workbench.
 */

import { Button } from '@/components/ui/button'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/shared/lib/utils'
import { Input } from '@/shared/ui/input'
import {
  AlertTriangle,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  HardDrive,
  Sliders,
} from 'lucide-react'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { formatBytes } from '../lib/sortAndFormat'
import {
  RVC_PRESETS,
  STANDARD_SAMPLE_RATES,
  type AudioSpecConfig,
  type DiskSpaceInfo,
  type ManifestFormat,
  type RetentionPolicy,
  type RvcProcessMode,
  type SampleFormatCodec,
} from '../types'

interface RvcConfigPanelProps {
  mode: RvcProcessMode
  onModeChange: (mode: RvcProcessMode) => void
  audioSpec: AudioSpecConfig
  onAudioSpecChange: (next: AudioSpecConfig) => void
  retention: RetentionPolicy
  onRetentionChange: (next: RetentionPolicy) => void
  outputDir: string
  onChooseOutputDir: () => void
  outputFilename: string
  onOutputFilenameChange: (name: string) => void
  downloadConcurrency: number
  onDownloadConcurrencyChange: (n: number) => void
  convertConcurrency: number
  onConvertConcurrencyChange: (n: number) => void
  diskInfo: DiskSpaceInfo | null
  disabled: boolean
}

export function RvcConfigPanel({
  mode,
  onModeChange,
  audioSpec,
  onAudioSpecChange,
  retention,
  onRetentionChange,
  outputDir,
  onChooseOutputDir,
  outputFilename,
  onOutputFilenameChange,
  downloadConcurrency,
  onDownloadConcurrencyChange,
  convertConcurrency,
  onConvertConcurrencyChange,
  diskInfo,
  disabled,
}: RvcConfigPanelProps) {
  const { t } = useTranslation()
  const [customRateMode, setCustomRateMode] = useState<boolean>(
    !STANDARD_SAMPLE_RATES.includes(
      audioSpec.sampleRate as (typeof STANDARD_SAMPLE_RATES)[number],
    ),
  )
  const [advancedOpen, setAdvancedOpen] = useState<boolean>(false)

  const modes: { id: RvcProcessMode; title: string; desc: string }[] = [
    {
      id: 'oneClickFull',
      title: t('rvc.mode.oneClickFull'),
      desc: t('rvc.mode.oneClickFullDesc'),
    },
    {
      id: 'mergeExisting',
      title: t('rvc.mode.mergeExisting'),
      desc: t('rvc.mode.mergeExistingDesc'),
    },
    {
      id: 'extractLocalAudio',
      title: t('rvc.mode.extractLocalAudio'),
      desc: t('rvc.mode.extractLocalAudioDesc'),
    },
    {
      id: 'downloadAudioOnly',
      title: t('rvc.mode.downloadAudioOnly'),
      desc: t('rvc.mode.downloadAudioOnlyDesc'),
    },
  ]

  const isMergeMode = mode === 'oneClickFull' || mode === 'mergeExisting'

  const activePresetId = RVC_PRESETS.find(
    (p) =>
      p.sampleRate === audioSpec.sampleRate &&
      p.channels === audioSpec.channels &&
      p.sampleFmt === audioSpec.sampleFmt,
  )?.id

  return (
    <aside className="flex min-h-0 w-full flex-col gap-3 overflow-y-auto pr-1 min-[680px]:w-[290px] min-[680px]:shrink-0 xl:w-[360px]">
      {/* 1. Processing Mode */}
      <section className="md3-card p-4">
        <h2 className="mb-2.5 text-sm font-semibold">
          {t('rvc.section.mode')}
        </h2>
        <div className="grid grid-cols-1 gap-1.5">
          {modes.map((m) => {
            const active = mode === m.id
            return (
              <button
                key={m.id}
                type="button"
                disabled={disabled}
                onClick={() => onModeChange(m.id)}
                className={cn(
                  'rounded-2xl border px-3 py-2 text-left transition-colors disabled:opacity-60',
                  active
                    ? 'md3-chip-active font-medium'
                    : 'border-border/70 bg-background/60 hover:bg-accent/50',
                )}
              >
                <div className="text-xs font-medium">{m.title}</div>
                <div className="text-muted-foreground mt-0.5 text-[11px] font-normal">
                  {m.desc}
                </div>
              </button>
            )
          })}
        </div>
      </section>

      {/* 2. RVC Presets & Audio Spec */}
      {isMergeMode && (
        <section className="md3-card p-4">
          <div className="mb-2.5 flex items-center justify-between">
            <h2 className="text-sm font-semibold">
              {t('rvc.section.audioSpec')}
            </h2>
            <span className="text-muted-foreground text-[11px]">
              WAV · {audioSpec.sampleFmt}
            </span>
          </div>

          {/* RVC Quick Presets */}
          <div className="mb-3">
            <div className="text-muted-foreground mb-1.5 text-xs">
              {t('rvc.spec.presetsLabel')}
            </div>
            <div className="grid grid-cols-3 gap-1.5">
              {RVC_PRESETS.map((preset) => {
                const active = activePresetId === preset.id
                return (
                  <button
                    key={preset.id}
                    type="button"
                    disabled={disabled}
                    onClick={() => {
                      setCustomRateMode(false)
                      onAudioSpecChange({
                        ...audioSpec,
                        outputFormat: 'wav',
                        sampleFmt: preset.sampleFmt,
                        sampleRate: preset.sampleRate,
                        channels: preset.channels,
                      })
                    }}
                    className={cn(
                      'md3-chip border px-2.5 py-1.5 text-xs font-medium',
                      active
                        ? 'md3-chip-active'
                        : 'border-border/80 bg-background/70 hover:bg-accent/50',
                    )}
                  >
                    {preset.label}
                  </button>
                )
              })}
            </div>
            <p className="text-muted-foreground mt-1.5 text-[11px] leading-relaxed">
              {t('rvc.spec.presetHint')}
            </p>
          </div>

          {/* Sample Rate */}
          <div className="mb-3 space-y-1.5">
            <label className="text-xs font-medium">
              {t('rvc.spec.sampleRate')}
            </label>
            <div className="flex flex-wrap gap-1.5">
              {STANDARD_SAMPLE_RATES.map((sr) => {
                const active = !customRateMode && audioSpec.sampleRate === sr
                return (
                  <button
                    key={sr}
                    type="button"
                    disabled={disabled}
                    onClick={() => {
                      setCustomRateMode(false)
                      onAudioSpecChange({ ...audioSpec, sampleRate: sr })
                    }}
                    className={cn(
                      'md3-chip border px-2.5 py-1 text-[11px] tabular-nums',
                      active
                        ? 'md3-chip-active font-medium'
                        : 'border-border/80 bg-background/70 hover:bg-accent/50',
                    )}
                  >
                    {sr} Hz
                  </button>
                )
              })}
              <button
                type="button"
                disabled={disabled}
                onClick={() => setCustomRateMode(true)}
                className={cn(
                  'md3-chip border px-2.5 py-1 text-[11px]',
                  customRateMode
                    ? 'md3-chip-active font-medium'
                    : 'border-border/80 bg-background/70 hover:bg-accent/50',
                )}
              >
                {t('rvc.spec.custom')}
              </button>
            </div>
            {customRateMode && (
              <div className="mt-1.5 flex items-center gap-2">
                <Input
                  type="number"
                  min={8000}
                  max={192000}
                  step={1000}
                  disabled={disabled}
                  value={audioSpec.sampleRate}
                  onChange={(e) => {
                    const parsed = Number(e.target.value)
                    if (Number.isFinite(parsed) && parsed > 0) {
                      onAudioSpecChange({
                        ...audioSpec,
                        sampleRate: Math.round(parsed),
                      })
                    }
                  }}
                  className="h-8 rounded-xl text-xs"
                />
                <span className="text-muted-foreground text-xs">Hz</span>
              </div>
            )}
          </div>

          {/* Channels & PCM Format */}
          <div className="mb-3 grid grid-cols-2 gap-2">
            <div className="space-y-1">
              <label className="text-xs font-medium">
                {t('rvc.spec.channels')}
              </label>
              <div className="grid grid-cols-2 gap-1">
                {([1, 2] as const).map((ch) => (
                  <button
                    key={ch}
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      onAudioSpecChange({ ...audioSpec, channels: ch })
                    }
                    className={cn(
                      'md3-chip border py-1 text-xs',
                      audioSpec.channels === ch
                        ? 'md3-chip-active font-medium'
                        : 'border-border/80 bg-background/70 hover:bg-accent/50',
                    )}
                  >
                    {ch === 1 ? t('rvc.spec.mono') : t('rvc.spec.stereo')}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-1">
              <label htmlFor="rvc-sample-fmt" className="text-xs font-medium">
                {t('rvc.spec.encoding')}
              </label>
              <select
                id="rvc-sample-fmt"
                disabled={disabled}
                value={audioSpec.sampleFmt}
                onChange={(e) =>
                  onAudioSpecChange({
                    ...audioSpec,
                    sampleFmt: e.target.value as SampleFormatCodec,
                  })
                }
                className="bg-background border-input h-7 w-full rounded-xl border px-2 text-xs"
              >
                <option value="pcm_s16le">PCM 16-bit (LE)</option>
                <option value="pcm_s24le">PCM 24-bit (LE)</option>
                <option value="pcm_f32le">PCM 32-bit Float</option>
              </select>
            </div>
          </div>

          {/* Inter-clip Silence */}
          <div className="mb-2 space-y-1">
            <div className="flex items-center justify-between">
              <label
                htmlFor="rvc-inter-silence"
                className="text-xs font-medium"
              >
                {t('rvc.spec.interClipSilence')}
              </label>
              <span className="text-muted-foreground text-[11px] tabular-nums">
                {audioSpec.interClipSilenceMs === 0
                  ? t('rvc.spec.noSilence')
                  : `${audioSpec.interClipSilenceMs} ms`}
              </span>
            </div>
            <Input
              id="rvc-inter-silence"
              type="number"
              min={0}
              max={60000}
              step={100}
              disabled={disabled}
              value={audioSpec.interClipSilenceMs}
              onChange={(e) =>
                onAudioSpecChange({
                  ...audioSpec,
                  interClipSilenceMs: Math.max(
                    0,
                    Math.min(60000, Number(e.target.value) || 0),
                  ),
                })
              }
              className="h-8 rounded-xl text-xs"
            />
          </div>

          {/* Optional DSP Processing (All OFF by default) */}
          <div className="border-border/70 mt-3 border-t pt-2.5">
            <button
              type="button"
              onClick={() => setAdvancedOpen((v) => !v)}
              className="flex w-full items-center justify-between text-xs font-medium"
            >
              <span className="inline-flex items-center gap-1.5">
                <Sliders className="size-3.5" />
                {t('rvc.spec.optionalDsp')}
              </span>
              {advancedOpen ? (
                <ChevronUp className="size-3.5" />
              ) : (
                <ChevronDown className="size-3.5" />
              )}
            </button>

            {advancedOpen && (
              <div className="mt-2.5 space-y-2.5">
                <p className="text-muted-foreground text-[11px] leading-relaxed">
                  {t('rvc.spec.dspWarning')}
                </p>

                {(
                  [
                    ['normalizeLoudness', t('rvc.spec.normalizeLoudness')],
                    ['denoise', t('rvc.spec.denoise')],
                    ['removeSilence', t('rvc.spec.removeSilence')],
                    ['fadeInOut', t('rvc.spec.fadeInOut')],
                  ] as const
                ).map(([field, label]) => (
                  <div
                    key={field}
                    className="flex items-center justify-between gap-2"
                  >
                    <span className="text-xs">{label}</span>
                    <Switch
                      disabled={disabled}
                      checked={audioSpec[field]}
                      onCheckedChange={(checked) =>
                        onAudioSpecChange({ ...audioSpec, [field]: checked })
                      }
                    />
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
      )}

      {/* 3. Output Path, Retention & Concurrency */}
      <section className="md3-card space-y-3 p-4">
        <h2 className="text-sm font-semibold">{t('rvc.section.output')}</h2>

        <div className="space-y-1.5">
          <label className="text-xs font-medium">
            {t('rvc.output.folder')}
          </label>
          <div className="flex items-center gap-2">
            <Input
              readOnly
              value={outputDir}
              placeholder={t('rvc.output.folderPlaceholder')}
              className="h-8 flex-1 rounded-xl text-xs"
            />
            <Button
              size="sm"
              variant="outline"
              disabled={disabled}
              className="h-8 rounded-full px-3"
              onClick={onChooseOutputDir}
            >
              <FolderOpen className="size-3.5" />
            </Button>
          </div>
        </div>

        {isMergeMode && (
          <div className="space-y-1.5">
            <label
              htmlFor="rvc-output-filename"
              className="text-xs font-medium"
            >
              {t('rvc.output.filename')}
            </label>
            <Input
              id="rvc-output-filename"
              disabled={disabled}
              value={outputFilename}
              onChange={(e) => onOutputFilenameChange(e.target.value)}
              placeholder="rvc_dataset.wav"
              className="h-8 rounded-xl text-xs"
            />
          </div>
        )}

        {/* Retention Policy */}
        {isMergeMode && (
          <div className="space-y-2 border-t pt-2.5">
            <div className="text-xs font-medium">
              {t('rvc.output.retentionTitle')}
            </div>

            <div className="flex items-center justify-between gap-2">
              <span className="text-xs">
                {t('rvc.output.keepOriginalDownloads')}
              </span>
              <Switch
                disabled={disabled || retention.keepOnlyMerged}
                checked={
                  !retention.keepOnlyMerged && retention.keepOriginalDownloads
                }
                onCheckedChange={(checked) =>
                  onRetentionChange({
                    ...retention,
                    keepOriginalDownloads: checked,
                  })
                }
              />
            </div>

            <div className="flex items-center justify-between gap-2">
              <span className="text-xs">
                {t('rvc.output.keepNormalizedWavs')}
              </span>
              <Switch
                disabled={disabled || retention.keepOnlyMerged}
                checked={
                  !retention.keepOnlyMerged && retention.keepNormalizedWavs
                }
                onCheckedChange={(checked) =>
                  onRetentionChange({
                    ...retention,
                    keepNormalizedWavs: checked,
                  })
                }
              />
            </div>

            <div className="flex items-center justify-between gap-2">
              <span className="text-xs">{t('rvc.output.keepOnlyMerged')}</span>
              <Switch
                disabled={disabled}
                checked={retention.keepOnlyMerged}
                onCheckedChange={(checked) =>
                  onRetentionChange({
                    ...retention,
                    keepOnlyMerged: checked,
                  })
                }
              />
            </div>

            <p className="text-muted-foreground text-[11px]">
              {t('rvc.output.localSafeNote')}
            </p>

            {/* Manifest Export */}
            <div className="space-y-1 pt-1">
              <label
                htmlFor="rvc-manifest-format"
                className="text-xs font-medium"
              >
                {t('rvc.output.manifestFormat')}
              </label>
              <select
                id="rvc-manifest-format"
                disabled={disabled}
                value={retention.exportManifest}
                onChange={(e) =>
                  onRetentionChange({
                    ...retention,
                    exportManifest: e.target.value as ManifestFormat,
                  })
                }
                className="bg-background border-input h-8 w-full rounded-xl border px-2.5 text-xs"
              >
                <option value="json">JSON</option>
                <option value="csv">CSV</option>
                <option value="both">JSON + CSV</option>
                <option value="none">{t('rvc.output.manifestNone')}</option>
              </select>
            </div>
          </div>
        )}

        {/* Concurrency */}
        <div className="grid grid-cols-2 gap-2 border-t pt-2.5">
          <div className="space-y-1">
            <label htmlFor="rvc-dl-conc" className="text-xs font-medium">
              {t('rvc.output.downloadConcurrency')}
            </label>
            <Input
              id="rvc-dl-conc"
              type="number"
              min={1}
              max={8}
              disabled={disabled}
              value={downloadConcurrency}
              onChange={(e) =>
                onDownloadConcurrencyChange(
                  Math.max(1, Math.min(8, Number(e.target.value) || 1)),
                )
              }
              className="h-8 rounded-xl text-xs"
            />
          </div>
          <div className="space-y-1">
            <label htmlFor="rvc-conv-conc" className="text-xs font-medium">
              {t('rvc.output.convertConcurrency')}
            </label>
            <Input
              id="rvc-conv-conc"
              type="number"
              min={1}
              max={6}
              disabled={disabled}
              value={convertConcurrency}
              onChange={(e) =>
                onConvertConcurrencyChange(
                  Math.max(1, Math.min(6, Number(e.target.value) || 1)),
                )
              }
              className="h-8 rounded-xl text-xs"
            />
          </div>
        </div>

        {/* Disk Space Indicator */}
        {diskInfo && (
          <div
            className={cn(
              'rounded-2xl border p-2.5 text-xs',
              !diskInfo.sufficient
                ? 'border-destructive/30 bg-destructive/10 text-destructive'
                : diskInfo.exceedsStandardWav4gb
                  ? 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300'
                  : 'border-border/70 bg-muted/40 text-muted-foreground',
            )}
          >
            <div className="flex items-center gap-1.5 font-medium">
              {!diskInfo.sufficient || diskInfo.exceedsStandardWav4gb ? (
                <AlertTriangle className="size-3.5 shrink-0" />
              ) : (
                <HardDrive className="size-3.5 shrink-0" />
              )}
              <span>
                {t('rvc.disk.available')}:{' '}
                {formatBytes(diskInfo.availableBytes)}
              </span>
            </div>
            <div className="mt-0.5 text-[11px]">
              {t('rvc.disk.estimatedNeed')}:{' '}
              {formatBytes(diskInfo.estimatedRequiredBytes)}
            </div>
            {!diskInfo.sufficient && (
              <div className="mt-1 font-medium">
                {t('rvc.disk.insufficient')}
              </div>
            )}
            {diskInfo.exceedsStandardWav4gb && (
              <div className="mt-1">{t('rvc.disk.rf64Notice')}</div>
            )}
          </div>
        )}
      </section>
    </aside>
  )
}
