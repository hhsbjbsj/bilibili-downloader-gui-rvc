import { mockInvoke, renderWithProviders } from '@/test/test-utils'
import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { RvcWorkbench } from './RvcWorkbench'

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}))

vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(() => Promise.resolve(() => {})),
  }),
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(() => Promise.resolve(null)),
}))

describe('RvcWorkbench UI', () => {
  beforeEach(() => {
    mockInvoke.mockReset()
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'rvc_load_session') return null
      if (cmd === 'rvc_save_session') return undefined
      if (cmd === 'rvc_check_disk_space') {
        return {
          path: 'C:/out',
          availableBytes: 50_000_000_000,
          estimatedRequiredBytes: 100_000_000,
          estimatedWavBytes: 10_000_000,
          sufficient: true,
          exceedsStandardWav4gb: false,
        }
      }
      return null
    })
  })

  it('renders RVC presets (32k/40k/48k) and updates sample rate on click', async () => {
    const user = userEvent.setup()
    renderWithProviders(<RvcWorkbench />)

    const preset32 = await screen.findByRole('button', { name: 'RVC 32k' })
    const preset40 = screen.getByRole('button', { name: 'RVC 40k' })
    const preset48 = screen.getByRole('button', { name: 'RVC 48k' })

    expect(preset32).toBeInTheDocument()
    expect(preset40).toBeInTheDocument()
    expect(preset48).toBeInTheDocument()

    await user.click(preset40)
    await waitFor(() => {
      expect(preset40.className).toContain('md3-chip-active')
    })
  })

  it('parses Bilibili links and opens selection dialog', async () => {
    const user = userEvent.setup()
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'rvc_load_session') return null
      if (cmd === 'rvc_save_session') return undefined
      if (cmd === 'rvc_parse_bilibili_batch') {
        return {
          items: [
            {
              key: 'BV1GJ411x7h7:1001',
              bvid: 'BV1GJ411x7h7',
              cid: 1001,
              page: 1,
              totalPages: 2,
              title: '角色语音合集',
              partTitle: '第1期',
              displayTitle: '角色语音合集 - P1 第1期',
              coverUrl: '',
              durationSec: 120,
              sourceKind: 'multiPart',
              originalIndex: 0,
              canonicalUrl: 'https://www.bilibili.com/video/BV1GJ411x7h7?p=1',
            },
          ],
          skippedDuplicates: 1,
          errors: [],
        }
      }
      return null
    })

    renderWithProviders(<RvcWorkbench />)

    const textarea = screen.getByPlaceholderText('rvc.import.biliPlaceholder')
    await user.type(textarea, 'BV1GJ411x7h7')
    const parseBtn = screen.getByRole('button', {
      name: /rvc\.import\.parseBili|Parse Bilibili|解析 B 站链接/,
    })
    await user.click(parseBtn)

    await waitFor(() => {
      expect(screen.getByText('角色语音合集 - P1 第1期')).toBeInTheDocument()
    })
  })
})
