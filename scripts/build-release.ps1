<#
.SYNOPSIS
    打发布包。会先校验运行时资源是否齐备，再调用 tauri build。

.DESCRIPTION
    `tauri.conf.json` 里只声明了体积小、随源码走的资源。三个大文件
    （kmp-wn.db / model_quantized.onnx / onnxruntime.dll）由
    `tauri.release.conf.json` 追加进来 —— 这样日常 `cargo test` / `pnpm tauri dev`
    在没有大文件时也能跑，而发布包不会静默少功能。

    本脚本的作用就是：**在打包前把这三件事变成硬失败**。
    缺文件时装出来的应用会少能力却不报错；这正是最容易在发布时踩的坑。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1

.EXAMPLE
    # 只重打包、不重建前端
    powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 -SkipFrontend
#>
[CmdletBinding()]
param(
    [switch]$SkipFrontend
)

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$ResDir = Join-Path $Root "src-tauri\resources"

$Required = @(
    @{ Path = "kmp-wn.db";                  Bytes = 38424576; What = "词库检索" }
    @{ Path = "embed\model_quantized.onnx"; Bytes = 24246418; What = "语义相似度" }
    @{ Path = "embed\onnxruntime.dll";      Bytes = 17253728; What = "本地推理" }
)

Write-Host ""
Write-Host "发布包构建前检查" -ForegroundColor Cyan
Write-Host ""

$missing = @()
foreach ($r in $Required) {
    $full = Join-Path $ResDir $r.Path
    if (-not (Test-Path -LiteralPath $full)) {
        Write-Host ("  ✗ {0,-30} 缺失（提供 {1}）" -f $r.Path, $r.What) -ForegroundColor Red
        $missing += $r.Path
        continue
    }
    $size = (Get-Item -LiteralPath $full).Length
    if ($size -ne $r.Bytes) {
        Write-Host ("  ! {0,-30} 大小不符（期望 {1}，实际 {2}）" -f $r.Path, $r.Bytes, $size) -ForegroundColor Yellow
        Write-Host "      仍会打包，但很可能是错误的或未下载完的文件。" -ForegroundColor Yellow
        continue
    }
    Write-Host ("  ✓ {0,-30} {1:N1} MB" -f $r.Path, ($size / 1MB)) -ForegroundColor Green
}

if ($missing.Count -gt 0) {
    Write-Host ""
    Write-Host "缺少以下运行时文件，拒绝打包：" -ForegroundColor Red
    $missing | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
    Write-Host ""
    Write-Host "先跑：powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1" -ForegroundColor Yellow
    Write-Host "（或从 Release 附件手动下载到 $ResDir）" -ForegroundColor Yellow
    Write-Host ""
    exit 1
}

# 探针是可选的：build.rs 会尝试现场发布，没有 dotnet 时跳过并告警。
$probe = Join-Path $ResDir "KmpProbe\KmpProbe.exe"
if (Test-Path -LiteralPath $probe) {
    Write-Host ("  ✓ {0,-30} {1:N1} MB" -f "KmpProbe/KmpProbe.exe", ((Get-Item -LiteralPath $probe).Length / 1MB)) -ForegroundColor Green
}
else {
    Write-Host "  ! KmpProbe/KmpProbe.exe 缺失 —— 圈选会降级到 OCR 路径（功能仍可用）" -ForegroundColor Yellow
}

Write-Host ""
if (-not $SkipFrontend) {
    Write-Host "构建前端..." -ForegroundColor Cyan
    Push-Location $Root
    try { & pnpm build:release; if ($LASTEXITCODE -ne 0) { throw "前端构建失败" } }
    finally { Pop-Location }
}

Write-Host "打包（msi + nsis）..." -ForegroundColor Cyan
Push-Location $Root
try {
    & pnpm tauri build --config src-tauri/tauri.release.conf.json
    if ($LASTEXITCODE -ne 0) { throw "tauri build 失败" }
}
finally { Pop-Location }

Write-Host ""
Write-Host "完成。产物在 src-tauri\target\release\bundle\" -ForegroundColor Green
Write-Host ""
