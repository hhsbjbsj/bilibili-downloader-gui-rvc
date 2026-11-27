# RVC 音频素材工作台 — 实际测试与验收报告

- **测试日期**：2026-11-27
- **测试环境**：Windows 10/11 x64，Node.js v24.15.0，npm 11.12.1，Rust stable，系统安装 `ffmpeg` / `ffprobe`（`C:\ffmpeg\bin`）
- **项目目录**：`E:\bilibili-downloader-gui-rvc`

---

## 一、自动化与真实 FFmpeg 场景测试清单

| # | 验收场景 | 测试方式 | 实测结果 | 证据 / 说明 |
| --- | --- | --- | --- | --- |
| 1 | 批量导入多个 B 站链接 + 去重 | Rust 单元测试 + 真实 B 站公开 API + 前端组件测试 | **通过** | `parses_bv_av_share_text_short_links_and_playlists`、前端 `RvcWorkbench.test.tsx` 及实测 `BV1GJ411x7h7` + `BV17x411w7KC` 均正常解析与去重 |
| 2 | 解析多 P 视频 | 真实 B 站 API 请求 | **通过** | 实测 `BV17x411w7KC` 正确返回 10 个分 P 元数据 |
| 3 | 从 B 站视频直接下载独立音轨 | 真实 B 站 DASH playurl + FFprobe 验证 | **通过** | 实测 `BV1GJ411x7h7` 直接下载 DASH 独立音轨 2.6 MB（`2,731,668 bytes`），`ffprobe` 验证 `has_video=False, codec=aac, 48000 Hz, 2ch, 212.31s` |
| 4 | 从本地 MP4 文件提取音频 | 真实 FFmpeg 集成测试 `pipeline_extracts_audio_from_local_mp4_losslessly` | **通过** | 生成 1.2s H.264+AAC MP4 → 模式 2 无损流拷贝直出 `.m4a`，`ffprobe` 验证无视频轨、编码仍为 `aac`、时长吻合 |
| 5 | 导入 WAV / MP3 / M4A 混合素材 | 真实 FFmpeg 集成测试 `pipeline_merges_mixed_wav_mp3_m4a_in_reordered_sequence` | **通过** | 实测混合导入 `22050Hz Mono WAV`、`44100Hz Stereo MP3`、`48000Hz Stereo M4A`，FFprobe 真实识别格式并统一转换 |
| 6 | 拼接不同采样率、不同声道音频 | 真实 FFmpeg 集成测试（2 组） | **通过** | 统一为目标 `48000 Hz Mono pcm_s16le WAV` 与 `40000 Hz Mono pcm_s16le WAV`，输出校验全部通过 |
| 7 | 拖拽改变素材顺序后正确拼接 | 真实 FFmpeg 集成测试 + 前端自然排序测试 | **通过** | 重排为 `[第10期(1.8s), 第1期(0.6s), 第2期(1.2s)]` 并配置 200ms 间隔静音，输出总时长 4.0s，导出清单顺序与起止时间完全吻合；自然排序正确排列 `第1期、第2期、第3期、第10期` |
| 8 | 一次处理 100 个短音频文件 | 真实 FFmpeg 集成测试 `pipeline_processes_100_short_clips_and_exports_manifests` | **通过** | 并发规范化 100 个 WAV/FLAC 混合短音频 → 流式合并为 25.0s 40kHz 单声道 WAV + 导出 JSON & CSV 双清单 + 原始本地文件 100% 保留未删除 |
| 9 | 单个素材损坏或下载失败 | 真实 FFmpeg 集成测试 `pipeline_pauses_on_corrupt_item_then_merges_when_user_confirms_skip` | **通过** | 混入损坏文件时不会崩溃也不静默遗漏，准确返回 `awaiting_merge_decision` 暂停合并；用户显式确认 `SkipFailed` 后成功合并剩余有效素材 |
| 10 | 处理过程中取消任务 | 真实 FFmpeg 集成测试 `pipeline_respects_cancellation_token` | **通过** | 触发 `CancellationToken` 后立即返回 `cancelled`，无损坏输出残留 |
| 11 | 中文及特殊字符文件路径 | 真实 FFmpeg 集成测试 `real_ffmpeg_normalize_and_concat_with_chinese_path_and_mixed_specs` | **通过** | 路径 `中文 目录 (测试'素材)/第1期 语音.wav` 与 `合并输出_48k_单声道.wav` 均正常探测、转码、拼接与校验 |
| 12 | 输出文件时长、编码及声道检测 | `verify_merged_output` 自动校验 | **通过** | 每组拼接测试均经 FFprobe 校验 `container_format=wav`、`codec_name=pcm_s16le`、`sample_rate`、`channels` 及实际时长误差在容限内 |
| 13 | 原项目下载与工具功能回归测试 + V2 桥接与仅音频测试 | `cargo test --lib` + 前端 Vitest / ESLint / TypeScript | **通过** | Rust 全部 **714/714** 测试通过（0 失败）；`tsc -b --noEmit` 0 错误；`eslint .` 0 错误；前端 20 个核心测试套件共 **226/226** 项全部通过（含新增 `rvcBridgeSlice.test.ts`、`BatchSettingsBar.test.tsx`、`runner.test.ts`、`locales.test.ts` 与 `pages.test.ts`） |
| 14 | Windows 安装包与便携版构建测试（V1.1.0） | `scripts/build-windows-rvc.ps1` | **通过** | 已同时生成 NSIS 安装包 `bilibili-downloader-gui_1.80.0_x64-setup.exe`（25.30 MB，SHA256: `81F8A30AEF9505A73DE39BC7ADB6C132A84E137F034C7D04357469CEB08C57EA`）与内置 `ffmpeg.exe` + `ffprobe.exe` 的便携版 `bilibili-downloader-gui-rvc_1.80.0_Windows_x64-portable.zip`（28.83 MB，SHA256: `CEBE3BD70BA6AE4FE542888063F661E31CD96A22A616B70E864C6CE85F3E80C3`），且便携包内置 FFmpeg 已通过 48kHz 单声道 `pcm_s16le` 实测编码校验 |

---

## 二、已知问题与环境限制说明

1. **未登录状态下的 B 站接口权限限制**：
   - 遵循 B 站正常访问权限策略，不实现任何会员付费、区域限制或 DRM 绕过功能。
   - UP 主空间投稿列表（`/x/space/wbi/arc/search`）在未登录或高频访问时可能触发 B 站风控返回 `-352` / `-401`，建议先通过原项目内置登录功能（扫码 / Firefox / 手动 Cookie）登录自己的 B 站账号后再导入大批量 UP 主列表。
2. **原项目 `generate-theme-presets.test.ts` 在 Windows CRLF 检出下的既有差异**：
   - 未修改任何样式预设文件时，由于 Windows Git 默认 `autocrlf=true` 将 `src/styles/theme-presets.css` 检出为 CRLF，原项目的 `scripts/generate-theme-presets.test.ts` 字符串精确比对会报换行符差异（与本次二次开发无关，且本次开发未修改生成文件）。
3. **单文件超过 4 GB WAV 兼容性**：
   - 后端已启用 `-rf64 auto`，确保超过 4 GB 的超长音频不会截断或损坏；极少数非常老旧的第三方软件若不支持 RF64 标准，建议拆分为多个批次导出或在外部切分软件中分段处理。
4. **Windows WebView2 运行时要求**：
   - Tauri 2 桌面应用依赖 Microsoft Edge WebView2 Runtime（Windows 11 默认内置，Windows 10 如未安装可由 NSIS 安装包自动引导安装）。
