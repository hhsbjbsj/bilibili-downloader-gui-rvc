[English](README.md) | [日本語](README.ja.md) | 简体中文 | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md)

<div align="center">

# Bilibili Downloader GUI

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./public/app-image(searched)_zh.png">
  <img src="./public/app-image(searched)_zh_light.png" alt="App Image">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./public/app-image(url)_zh.png">
  <img src="./public/app-image(url)_zh_light.png" alt="App Image (Fetch by URL)">
</picture>

<img src="./public/app-demo_en.webp" alt="App Demo">

[![Windows](https://img.shields.io/badge/Windows-Supported-0078D6?style=flat&logo=data:image/svg%2bxml;base64,PHN2ZyByb2xlPSJpbWciIHZpZXdCb3g9IjAgMCAyNCAyNCIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIj48dGl0bGU+V2luZG93cyAxMTwvdGl0bGU+PHBhdGggZmlsbD0iIzAwQTRFRiIgZD0iTTAsMEgxMS4zNzdWMTEuMzcySDBaTTEyLjYyMywwSDI0VjExLjM3MkgxMi42MjNaTTAsMTIuNjIzSDExLjM3N1YyNEgwWm0xMi42MjMsMEgyNFYyNEgxMi42MjMiLz48L3N2Zz4=)](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_Windows_x64-setup.exe)
[![macOS](https://img.shields.io/badge/macOS-Supported-000000?style=flat&logo=apple&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_macOS_arm64.dmg)
[![Linux](https://img.shields.io/badge/Linux-Community_Supported-FCC624?style=flat&logo=linux&logoColor=black)](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_Linux_x64.deb)
[![Downloads](https://img.shields.io/github/downloads/j4rviscmd/bilibili-downloader-gui/total?style=flat&color=blue&logo=github&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/releases)<br/>
[![Latest Release](https://img.shields.io/github/v/release/j4rviscmd/bilibili-downloader-gui?style=flat&color=green&label=Latest&logo=github&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest)
[![Last Commit](https://img.shields.io/github/last-commit/j4rviscmd/bilibili-downloader-gui/main?style=flat&color=1F6FEB&label=Last%20Update&logo=git&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/commits/main)
[![CI](https://img.shields.io/github/actions/workflow/status/j4rviscmd/bilibili-downloader-gui/ci.yml?style=flat&label=CI&color=brightgreen&logo=githubactions&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/actions/workflows/ci.yml)
[![CodeQL](https://img.shields.io/github/actions/workflow/status/j4rviscmd/bilibili-downloader-gui/codeql.yml?style=flat&label=CodeQL&color=brightgreen&logo=githubactions&logoColor=white)](https://github.com/j4rviscmd/bilibili-downloader-gui/actions/workflows/codeql.yml)
[![CodeRabbit](https://img.shields.io/badge/CodeRabbit-AI%20Code%20Review-FF5700?logo=coderabbit&logoColor=white)](https://coderabbit.ai)
[![OpenSSF Scorecard](https://img.shields.io/ossf-scorecard/github.com/j4rviscmd/bilibili-downloader-gui?style=flat&label=OpenSSF%20Scorecard)](https://scorecard.dev/viewer/?uri=github.com/j4rviscmd/bilibili-downloader-gui)
[![Codecov](https://img.shields.io/codecov/c/github/j4rviscmd/bilibili-downloader-gui?style=flat&label=Codecov&logo=codecov&logoColor=white)](https://codecov.io/gh/j4rviscmd/bilibili-downloader-gui)
[![License](https://img.shields.io/badge/License-MIT-018FF5?style=flat&logo=opensourceinitiative&logoColor=white)](LICENSE)

## Windows、macOS 和 Linux Bilibili 视频下载器

无广告，无追踪。100% 免费。

**官网:** [bilibili视频下载器](https://j4rviscmd.github.io/bilibili-downloader-gui/zh/) · [下载指南](https://j4rviscmd.github.io/bilibili-downloader-gui/zh/guides/how-to-download/)

</div>

---

## RVC 音频素材工作台（二次开发新增功能）

本分支基于开源项目 [`j4rviscmd/bilibili-downloader-gui`](https://github.com/j4rviscmd/bilibili-downloader-gui)（MIT 许可证，完整保留原作者版权声明与全部原有功能）进行深度二次开发，在左侧主导航中新增独立页面 **「音频素材工作台」**，专为 **RVC（Retrieval-based Voice Conversion）声音模型训练前的数据集预处理** 打造。

### 核心自动化流程

```text
B 站链接 / 本地视频 / 本地音频 → 批量导入 → 直下独立音轨 / 无损提取 → 规格统一 (WAV) → 按队列精确顺序流式拼接 → 完整 WAV 导出 + 时间轴清单 + 完整性校验
```

### 主要能力一览

1. **B 站素材批量导入（独立音轨优先）**
   - 支持单个/多行 B 站链接、分享文本、BV/AV 号、`b23.tv` 短链、多 P 视频、合集（Season）、系列（Series）、番剧及公开权限范围内的 UP 主投稿列表导入。
   - 自动去重并提示重复项数量；解析后可按「原视频顺序 / 自然数字排序 / 按名称」排序并批量勾选加入队列。
   - **优先直接下载 DASH 独立音轨**（不下载视频流），大幅节省流量、磁盘与时间；仅在无独立音轨（老旧 `durl` 封装）时自动回退至视频下载 + 无损提取音轨。
2. **本地音视频混合导入（基于 FFprobe 实际内容探测）**
   - 支持文件选择、文件夹递归导入与窗口拖拽导入；支持本地视频（MP4/MKV/AVI/MOV/FLV/WEBM）、本地音频（WAV/MP3/M4A/AAC/FLAC/OGG/OPUS）与 B 站在线素材混合排队。
   - 通过 `ffprobe`（缺失时自动回退至 `ffmpeg -i` 二进制头解析）检测真实容器、多音轨、采样率、声道与时长，不依赖后缀名判断；自动识别无音轨文件并标红提示。
3. **素材队列与精确排序**
   - 支持拖拽排序（`@dnd-kit`）、**自然数字排序**（正确区分 `第1期、第2期、第3期、第10期`）、按名称排序、按原视频顺序排序、批量勾选/删除、失败重试、多音轨切换与内置**音频试听播放器**。
4. **RVC 安全音频规格统一与流式拼接**
   - 提供 **RVC 32k / 40k / 48k** 快速预设，默认输出 `WAV / PCM signed 16-bit LE / 48000 Hz / 单声道 (Mono)`；支持 `16000 / 22050 / 32000 / 40000 / 44100 / 48000 Hz` 及自定义采样率。
   - 所有可能改变原始人声特征的算法（音量标准化、降噪、静音删除、淡入淡出）**默认全部关闭**；素材间默认无重叠、不插静音拼接，也支持按需插入指定毫秒数静音。
   - 采用 FFmpeg 磁盘流式 `concat` 拼接 + `-rf64 auto`（超过 4 GB 自动升级为 RF64 WAV），不将大批量音频加载到内存，禁止 WAV 二进制拼接。
   - 合并后自动通过 FFprobe 校验文件存在性、可读性、编码、采样率、声道及实际总时长。
5. **四种处理模式与清单导出**
   - 模式 1：仅下载 B 站原始音频
   - 模式 2：批量从本地视频无损提取音频（优先 `-c:a copy`）
   - 模式 3：合并本地及已下载素材为单个 WAV
   - 模式 4（推荐）：一键下载、提取、转换并合并
   - 可选导出含顺序、来源、起止时间（秒 & `HH:MM:SS.mmm`）的 **JSON / CSV 清单**；支持中间文件保留策略，且**永不删除用户导入的本地原始文件**。
6. **大批量任务稳定性与容错**
   - 独立可配置下载并发数（1–8）与转换并发数（1–6）；网络失败自动重试并刷新签名链接；下载缓存防重复下载。
   - 单个素材失败不崩溃整批任务；**合并前如存在失败项必定弹窗请用户确认（重试失败项 / 跳过失败项并合并 / 取消合并），严禁静默遗漏**。
   - 任务取消立即终止 FFmpeg 子进程并清理临时文件；支持异常退出后启动自动恢复队列与进度；提供可复制运行日志（不记录任何 Cookie 或凭据）。

### Windows 本地构建说明

确保已安装 Node.js >= 20、Rust（stable）与 FFmpeg，在项目根目录执行：

```powershell
# 一键构建 Windows x64 NSIS 安装包 + 内置 FFmpeg/FFprobe 的便携 ZIP
powershell -ExecutionPolicy Bypass -File scripts/build-windows-rvc.ps1
```

产物输出到 `artifacts/windows/`，详细变更与测试结果见 [CHANGELOG.rvc.md](./CHANGELOG.rvc.md) 与 [docs/RVC_TEST_REPORT.md](./docs/RVC_TEST_REPORT.md)。

---

## 安装

### 方式 A：安装器（推荐）

| 平台                      | 下载                                                                                                                                                                         |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **macOS (Apple Silicon)** | [bilibili-downloader-gui_macOS_arm64.dmg](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_macOS_arm64.dmg)             |
| **macOS (Intel)**         | [bilibili-downloader-gui_macOS_x64.dmg](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_macOS_x64.dmg)                 |
| **Windows**               | [bilibili-downloader-gui_Windows_x64-setup.exe](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_Windows_x64-setup.exe) |
| **Linux (deb)**           | [bilibili-downloader-gui_Linux_x64.deb](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_Linux_x64.deb)                 |
| **Linux (AppImage)**      | [bilibili-downloader-gui_Linux_x64.AppImage](https://github.com/j4rviscmd/bilibili-downloader-gui/releases/latest/download/bilibili-downloader-gui_Linux_x64.AppImage)       |

> [!NOTE]
> macOS 构建使用临时代码签名（未经 Apple 公证）。首次启动时，请前往 **系统设置 > 隐私与安全性** 并点击 **仍要打开**。或者运行：
>
> ```bash
> xattr -dr com.apple.quarantine "/Applications/bilibili-downloader-gui.app"
> ```

> [!NOTE]
> 自 v1.62.0 起，Linux 版本在 Ubuntu 24.04 上编译，需要 glibc 2.39 或更高版本（Debian 13+、Ubuntu 24.04+）。
> 在 Ubuntu 22.04、Debian 12 等较旧的发行版上，v1.62.0 及之后的版本会因 `GLIBC_2.39 not found`
> 错误无法启动——请勿在这些系统上更新应用。

> [!NOTE]
> Linux 版由社区支持：维护者没有 Linux 环境，发布版本仅由 CI 构建，未经实际测试。
> 如果你遇到 Linux 特有的问题，请自行调查、在本机验证修复，并提交拉取请求。

Windows 安装器支持选择安装语言。应用首次启动时，会在安装 FFmpeg 前让你选择默认语言，
并按系统/浏览器语言预选；之后可在设置中修改。

### 方式 B：便携 ZIP 版（仅 Windows）

Release 页面还提供两个 Windows x64 ZIP 便携版：

- `Windows_x64-light.zip`：轻量版，首次启动时下载 FFmpeg。
- `Windows_x64-with-ffmpeg.zip`：内置 FFmpeg 及其许可证、构建说明和源码链接，安装 FFmpeg 无需联网。

请完整解压后运行。两种版本都需要 Microsoft Edge WebView2 Runtime，设置保存在应用数据目录。
内置 FFmpeg 会复制到配置的库目录，之后更新应用仍可继续使用。

> [!WARNING]
> ZIP 版本不会自动更新，请定期查看
> [Release 页面](https://github.com/j4rviscmd/bilibili-downloader-gui/releases)
> 并手动更新。

<!-- China-only note: the paragraph below is intentionally absent from
     README.md and other language READMEs — keep it when syncing translations. -->

在线安装会用 5 秒超时检测主下载地址，主源不可达或安装失败时自动切换到
[npmmirror 国内镜像](https://registry.npmmirror.com/binary.html?path=ffmpeg-static/)，由国内 CDN 直接提供文件。
GitHub 主源和国内镜像使用同一份固定的 `ffmpeg-static` b6.1.1 构建，并按本机系统和架构选择文件。
所有下载都先按 `src-tauri/ffmpeg-binaries.json` 中上游公布的 SHA-256 校验，再解压并执行 AAC 编码验证。

## 功能特性

### 下载

- **高品质视频下载** - 可选择 8K/4K/1080p/720p/HDR10/杜比视界 等任意画质
- **番剧（动画/剧集）支持** - 除了普通视频，还可下载动画和剧集各集
- **多部分视频批量保存** - 自动下载课程、番剧等所有部分
- **高速稳定下载** - CDN 自动切换，网络错误时自动重试
- **下载队列** - 下载进行中也可继续搜索和追加；下载页最多4个分P并行消化，底部进度条显示总览
- **速度限制** - 限制下载传输速率，对进行中的下载立即生效
- **字幕嵌入** - 软/硬字幕选择，多语言及 AI 字幕支持，还可配置默认字幕模式与硬字幕优先语言
- **高解析度音频** - 支持 Dolby Atmos 和 Hi-Res Lossless

### 本地 MP4 工具

- **剪辑** - 指定开始/结束时间裁切本地 MP4（无损流复制或重新编码）
- **合并** - 将多个 MP4 文件合并为一个（编码不一致时自动重新编码）
- **音频提取** - 从本地 MP4 提取音频为 MP3/M4A，可选比特率
- **GIF / WebM 生成** - 从本地 MP4 片段生成 GIF 动画（256 色）或无声 WebM，可选宽度和帧率
- **旋转** - 将本地 MP4 旋转 90/180/270 度（快速元数据方式或精确重新编码）

### Bilibili 集成

- **收藏夹** - 浏览并下载 Bilibili 收藏夹中的视频
- **观看历史** - 直接从 Bilibili 观看历史中下载
- **视频搜索** - 在应用内按关键词搜索 Bilibili 视频（无需登录），支持排序/时长/分区筛选，直达下载设置
- **热门视频** - 浏览热门视频与个性化的“为你推荐”
- **应用内预览** - 从搜索缩略图播放视频，下载前先确认内容
- **短链接自动展开** - b23.tv 短链接自动展开为完整视频地址

### 易用性

- **6语言界面** - 英语 / 日语 / 法语 / 西班牙语 / 中文 / 韩语
- **一键安装** - FFmpeg 自动安装（含功能验证），无需手动配置
- **自动更新** - 内置带签名验证的更新器和发布说明
- **历史搜索与导出** - 支持将下载历史导出为 JSON/CSV
- **主题** - 亮色/暗色主题、强调色和可调字体大小
- **启动页面** - 选择应用启动时打开的页面

### 认证方式

- **Firefox Cookie 自动检测** - 检测 Firefox 浏览器的 Cookie，无需手动登录即可下载高清视频
- **二维码登录** - 在应用内扫描二维码即可登录
- **手动 Cookie 粘贴** - 粘贴从浏览器 DevTools 复制的 `Cookie` 请求头，像二维码会话一样验证并保存
  - Cookie、二维码与手动登录可随时切换

### 隐私与安全

- **安全的凭证管理** - 二维码登录的凭证使用AES-256-GCM加密并本地存储。通过Argon2id密钥派生实现机器特定的保护。
- **本地存储** - 下载的视频仅保存在您的电脑上
- **无追踪** - 使用 Bilibili API、GitHub 更新服务和 FFmpeg 安装下载源，无遥测

## 贡献

欢迎 Issue 和 PR。

也欢迎翻译贡献 — 开发环境设置和指南请参阅 [CONTRIBUTING.md](./CONTRIBUTING.md)。

## 致谢

- Tauri 团队和社区
- shadcn/ui、Radix UI、sonner 等开源项目

## 许可证

> [!WARNING]
> 本应用仅供个人和教育使用。请遵守服务条款和版权法。<br/>
> 未经版权所有者许可，请勿下载或重新分发内容。<br/>
> 作者不对因使用本软件而产生的任何问题承担责任。

MIT License — 详情请参阅 [LICENSE](./LICENSE)。
