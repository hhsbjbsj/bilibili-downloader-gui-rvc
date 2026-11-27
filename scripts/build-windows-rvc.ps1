<#
.SYNOPSIS
  One-click Windows x64 build script for Bilibili Downloader GUI (RVC Audio Material Workbench edition).
  Produces both:
    1) NSIS Windows x64 installer (*_x64-setup.exe)
    2) Portable Windows x64 ZIP with bundled ffmpeg.exe (+ ffprobe.exe when available)

.EXAMPLE
  pwsh -File scripts/build-windows-rvc.ps1
  pwsh -File scripts/build-windows-rvc.ps1 -SkipInstaller
#>
param(
    [switch]$SkipInstaller,
    [string]$OutputDirectory = "artifacts/windows",
    [string]$LocalFfmpegBinDir = "C:\ffmpeg\bin"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RepoRoot

$TempRoot = Join-Path $RepoRoot ".tmp"
New-Item -ItemType Directory -Force -Path $TempRoot | Out-Null
$env:TEMP = $TempRoot
$env:TMP = $TempRoot

Write-Host "[1/4] Type-checking & building frontend..." -ForegroundColor Cyan
npm run build
if ($LASTEXITCODE -ne 0) { throw "Frontend build failed" }

Write-Host "[2/4] Building Tauri Windows x64 release..." -ForegroundColor Cyan
if ($SkipInstaller) {
    npm run tauri build -- --no-bundle
} elseif (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    $OverrideCfg = Join-Path $TempRoot "tauri.local-build.json"
    '{"bundle":{"createUpdaterArtifacts":false}}' | Set-Content $OverrideCfg -Encoding utf8
    npm run tauri build -- --bundles nsis --config $OverrideCfg
} else {
    npm run tauri build -- --bundles nsis
}
if ($LASTEXITCODE -ne 0) { throw "Tauri release build failed" }

$Version = (Get-Content "src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$ExePath = Join-Path $RepoRoot "src-tauri/target/release/bilibili-downloader-gui.exe"
if (-not (Test-Path $ExePath)) { throw "Release executable not found: $ExePath" }

$OutDirFull = Join-Path $RepoRoot $OutputDirectory
New-Item -ItemType Directory -Force -Path $OutDirFull | Out-Null

# Copy NSIS installer if built
$NsisDir = Join-Path $RepoRoot "src-tauri/target/release/bundle/nsis"
if (Test-Path $NsisDir) {
    Get-ChildItem $NsisDir -Filter "*.exe" | ForEach-Object {
        Copy-Item $_.FullName -Destination (Join-Path $OutDirFull $_.Name) -Force
        Write-Host "  Installer: $($_.Name)" -ForegroundColor Green
    }
}

Write-Host "[3/4] Assembling Windows x64 Portable ZIP (with FFmpeg + FFprobe)..." -ForegroundColor Cyan
$Stage = Join-Path $OutDirFull "portable-stage"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

Copy-Item $ExePath (Join-Path $Stage "bilibili-downloader-gui.exe")
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $Stage "LICENSE.txt")

$FfmpegTargetBin = Join-Path $Stage "ffmpeg\ffmpeg-master-latest-win64-gpl\bin"
New-Item -ItemType Directory -Force -Path $FfmpegTargetBin | Out-Null

$LocalFfmpeg = Join-Path $LocalFfmpegBinDir "ffmpeg.exe"
$LocalFfprobe = Join-Path $LocalFfmpegBinDir "ffprobe.exe"

if (Test-Path $LocalFfmpeg) {
    Write-Host "  Bundling local ffmpeg.exe from $LocalFfmpegBinDir"
    Copy-Item $LocalFfmpeg (Join-Path $FfmpegTargetBin "ffmpeg.exe")
    if (Test-Path $LocalFfprobe) {
        Write-Host "  Bundling local ffprobe.exe from $LocalFfmpegBinDir"
        Copy-Item $LocalFfprobe (Join-Path $FfmpegTargetBin "ffprobe.exe")
    }
} else {
    Write-Host "  Local FFmpeg not found; downloading pinned ffmpeg-static from manifest..."
    $Manifest = Get-Content "src-tauri/ffmpeg-binaries.json" -Raw | ConvertFrom-Json
    $Asset = $Manifest.artifacts.'win32-x64'
    $Url = "$($Manifest.mirror)/$($Manifest.version)/$($Asset.filename)"
    $GzPath = Join-Path $TempRoot "ffmpeg-win32-x64.gz"
    Invoke-WebRequest -Uri $Url -OutFile $GzPath -TimeoutSec 180
    if ((Get-FileHash $GzPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Asset.sha256) {
        throw "FFmpeg SHA256 mismatch!"
    }
    $InStream = [System.IO.File]::OpenRead($GzPath)
    try {
        $Gzip = [System.IO.Compression.GZipStream]::new($InStream, [System.IO.Compression.CompressionMode]::Decompress)
        try {
            $OutStream = [System.IO.File]::Create((Join-Path $FfmpegTargetBin "ffmpeg.exe"))
            try { $Gzip.CopyTo($OutStream) } finally { $OutStream.Dispose() }
        } finally { $Gzip.Dispose() }
    } finally { $InStream.Dispose() }
}

# Validate bundled FFmpeg encode probe
& (Join-Path $FfmpegTargetBin "ffmpeg.exe") -hide_banner -f lavfi -i anullsrc=r=48000:cl=mono -t 0.05 -c:a pcm_s16le -f null -
if ($LASTEXITCODE -ne 0) { throw "Bundled FFmpeg validation failed!" }

@"
Bilibili Downloader GUI (RVC Audio Material Workbench Edition) v$Version

使用说明：
1. 解压整个 ZIP 文件夹后直接双击运行 bilibili-downloader-gui.exe。
2. 本便携包已内置 FFmpeg（及 FFprobe，如构建环境可用），首次启动将自动安装到本地应用库目录。
3. 需要 Windows 10/11 x64 与 Microsoft Edge WebView2 Runtime（Windows 11 默认自带）。
4. 原项目 MIT 许可证见 LICENSE.txt。
"@ | Set-Content (Join-Path $Stage "README.txt") -Encoding utf8

$PortableZip = Join-Path $OutDirFull "bilibili-downloader-gui-rvc_${Version}_Windows_x64-portable.zip"
if (Test-Path $PortableZip) { Remove-Item -Force $PortableZip }
Compress-Archive -Path "$Stage\*" -DestinationPath $PortableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $Stage

Write-Host "[4/4] Build complete! Output artifacts & SHA-256:" -ForegroundColor Green
Get-ChildItem $OutDirFull -File | ForEach-Object {
    $Hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
    $SizeMB = [math]::Round($_.Length / 1MB, 2)
    Write-Host ("  {0} ({1} MB)  SHA256={2}" -f $_.Name, $SizeMB, $Hash)
}
