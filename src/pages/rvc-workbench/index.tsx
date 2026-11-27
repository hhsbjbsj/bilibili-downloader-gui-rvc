import { RvcWorkbench } from '@/features/rvc-workbench'
import { usePageTitle } from '@/shared/hooks/usePageTitle'
import { PageTemplate } from '@/shared/layout'
import { useTranslation } from 'react-i18next'

/**
 * RVC Audio Material Workbench page mounted at `/rvc-workbench`.
 */
export function RvcWorkbenchContent() {
  const { t } = useTranslation()

  usePageTitle('rvc.title')

  return (
    <PageTemplate title={t('rvc.title')}>
      <div className="flex min-h-0 flex-1 flex-col">
        <RvcWorkbench />
      </div>
    </PageTemplate>
  )
}

export default RvcWorkbenchContent
