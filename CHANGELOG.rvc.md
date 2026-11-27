# Changelog — RVC 音频素材工作台（二次开发版）

基于上游项目 [`j4rviscmd/bilibili-downloader-gui`](https://github.com/j4rviscmd/bilibili-downloader-gui) `v1.80.0`（MIT License）进行的二次开发变更记录。原项目全部功能与版权声明均完整保留。

## [RVC-Workbench 1.1.0] - 2026-11-27

### 问题修复与体验升级（Fixed & Improved）

#### 1. 「URL 获取」新增「仅音频 (M4A)」下载模式

- **后端 (`src-tauri/src/handlers/bilibili.rs`)**：`DownloadOptions` 新增 `audio_only` 字段，路由至 `download_audio_only_impl`；开启后完全跳过视频流下载，优先直下 B 站 DASH 独立音轨（`dash.flac` / `dash.dolby` / `dash.audio`），并通过 FFmpeg 无损快速重封装（`-vn -c:a copy -movflags +faststart`）输出标准 `.m4a`（Hi-Res 为 `.flac`）；无 DASH 音轨时自动回退至 `durl` 下载并无损提取音轨。
- **前端 (`src/pages/search/BatchSettingsBar.tsx`, `src/features/video/`, `src/shared/queue/`)**：在批量设置栏新增 **「视频 (MP4) | 仅音频 (M4A)」** 分段切换按钮；切到仅音频模式时自动禁用视频清晰度与字幕设置并在下载队列显示音频标识。

#### 2. 「URL 获取」/「下载队列」与「音频素材工作台」全链路打通

- **Redux 跨页桥接 (`src/features/rvc-workbench/model/rvcBridgeSlice.ts`, `src/shared/queue/runner.ts`)**：新增 `rvcBridge` 状态与 **「下载完自动导入工作台」** 开关（默认开启）。下载任务完成瞬间自动把输出文件写入桥接队列，无论工作台页面是否已挂载都不会遗漏；首次挂载加载历史会话时采用无竞态合并策略，确保新导入素材不被历史快照覆盖。
- **快捷流转入口 (`src/pages/search/DownloadDock.tsx`, `src/pages/downloads/`)**：
  - 「URL 获取」底部操作栏新增 **「发送到工作台」** 按钮，可将已选分 P 直接送入工作台队列并跳转。
  - 「下载队列」为每条已完成记录新增单条 **「导入工作台」** 按钮，并在顶部新增 **「全部已完成导入工作台」** 批量按钮。

#### 3. 「音频素材工作台」布局、默认目录、并行探测与无损重封装修复

- **修复默认窗口（980×640）下素材队列被挤压的问题**：将工作台两栏响应式断点从 `lg:flex-row`（1024px）调整为 `min-[680px]:flex-row`，紧凑头部高度并为素材队列保留 `min-h-[220px]` 可视区，确保默认窗口尺寸下左队列、右参数面板、底部开始栏全部清晰可见。
- **修复首次启动 `outputDir` 为空导致开始按钮不可点的问题**：新增 `rvc_default_output_dir` 后端命令（按应用下载目录 → 系统下载目录 → 用户主目录回退），首次进入工作台即自动填入有效输出目录，并在按钮禁用时通过 Tooltip 明确提示原因。
- **修复本地批量导入卡顿与 DASH 音轨兼容性**：`rvc_probe_local_files` 改为 6 路并发探测（严格保持输入顺序）；`rvc::bilibili_batch` 下载完 DASH 音轨后追加快速无损重封装（`-vn -c:a copy -movflags +faststart`），保证输出 `.m4a` 在系统播放器与工作台试听条中均可正常播放与拖动进度；原生窗口拖拽监听新增 `/rvc-workbench` 路由守卫，避免在其它页面拖拽误触导入。

---

## [RVC-Workbench 1.0.0] - 2026-11-27

### 新增功能（Added）

#### Rust 后端模块化架构 (`src-tauri/src/rvc/`)

- **`rvc::models`**：定义音频探测、B 站批量解析、音频规格配置（`AudioSpecConfig`）、4 种处理模式（`RvcProcessMode`）、中间文件保留策略（`RetentionPolicy`）、任务队列项、校验报告、清单条目与自然数字排序比较器（`natural_cmp`）。
- **`rvc::probe`**：基于 `ffprobe -print_format json`（并在缺失 `ffprobe` 时自动回退至 `ffmpeg -i` 二进制头解析）检测真实容器格式、多音轨列表、采样率、声道与时长，自动标记无音轨文件；提供本地文件夹递归扫描（自然数字排序）。
- **`rvc::audio_ops`**：
  - 全程采用参数数组调用 FFmpeg 子进程，杜绝 Shell 拼接注入；Windows 下统一配置 `CREATE_NO_WINDOW` 避免黑框闪现；通过 `CancellationToken` + `kill_on_drop(true)` 实现即时取消并终止子进程。
  - 实现无损优先音轨提取（`-c:a copy`，按编码匹配容器，失败回退至无损 PCM WAV）。
  - 实现 RVC 规格统一（默认 `WAV / pcm_s16le / 48000 Hz / Mono`，所有 DSP 处理默认关闭），并在输入已满足目标规格且未启用滤波时自动走快速直通路径。
  - 实现磁盘流式 `concat` 拼接与 `-rf64 auto`（自动突破 4 GB 标准 WAV 头限制），支持可选素材间静音插入与合并后完整度/时长自动校验。
- **`rvc::bilibili_batch`**：
  - 复用原项目 `BiliApi`、WBI 签名、Cookie 缓存与短链展开能力，新增批量多行解析（视频、BV/AV、b23.tv、多 P、合集、系列、番剧、UP 主投稿列表）与自动去重。
  - 优先直接下载 DASH 独立音轨（`dash.flac` / `dash.dolby` / `dash.audio`），不下载视频流；仅无独立音轨时回退至 `durl` 下载并无损提取音轨。
  - 内置下载缓存检测、3 次自动重试与 CDN 备链切换，日志严禁记录 Cookie 或令牌。
- **`rvc::pipeline`**：独立并发下载队列（1–8）与并发转换队列（1–6）、磁盘剩余空间检查（`fs2::available_space`）、单条失败隔离、**合并前失败素材决策门禁**（`awaiting_merge_decision`，杜绝静默遗漏）、JSON / UTF-8 BOM CSV 时间轴清单导出、安全中间文件清理（绝不删除用户本地导入文件）。
- **`rvc::preview`**：注册基于随机 Token 白名单的自定义协议 `rvc-audio://`，支持 HTTP `206 Partial Content` 分段流式试听与非原生容器（MKV/FLV/AVI/多音轨）自动缓存转码试听。
- **`rvc::session_store`**：复用 `utils::locked_json` 原子锁写，持久化工作台队列与配置，异常退出后重启自动识别中断任务并提供恢复入口。

#### 前端界面与 Material Design 3 体验 (`src/features/rvc-workbench/`, `src/pages/rvc-workbench/`)

- 主导航工具栏新增独立页面 **「音频素材工作台」**（`/rvc-workbench`）。
- 引入作用域化的 Material Design 3 浅色/深色表面层级样式（`src/styles/md3-workbench.css`），采用左导航 + 中导入/拖拽队列 + 右参数面板 + 底部常驻进度操作栏布局。
- 支持窗口原生拖拽文件/文件夹导入、`@dnd-kit` 拖拽排序、自然数字排序（`第1期, 第2期, 第3期, 第10期`）、多音轨选择、内置音频试听条、B 站解析结果多选弹窗、合并前失败决策弹窗与可复制实时日志弹窗。
- 完整同步 6 语言国际化键（`zh` / `en` / `ja` / `ko` / `es` / `fr`），通过 `locales.test.ts` 全量键一致校验。

#### 构建脚本与 CI

- 新增 Windows x64 一键构建脚本 `scripts/build-windows-rvc.ps1`（生成 NSIS 安装包 + 内置 `ffmpeg.exe` / `ffprobe.exe` 的便携 ZIP 及 SHA-256 校验值）。
- 新增 GitHub Actions 自动构建工作流 `.github/workflows/build-windows-rvc.yml`。

### 兼容性与保留项（Preserved）

- 原项目的所有页面（视频搜索、URL 获取、下载队列、下载历史、收藏、观看历史、裁剪、视频合并、单文件音频提取、分辨率、旋转、GIF、设置与登录）均保持原有代码与路由完整不受影响。
- 原项目全部 Rust 回归测试（714 项，含新增 24 项 RVC 测试）与前端核心测试全部通过。
