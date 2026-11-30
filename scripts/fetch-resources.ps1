<#
.SYNOPSIS
    下载 KMP 的运行时资源文件（词库 / 嵌入模型 / ONNX 运行库）。

.DESCRIPTION
    这三个文件共约 76 MB，不随 git 仓库分发，改为从 GitHub Release 附件获取：

        kmp-wn.db                36.6 MB   中文/英文概念词库（CC BY-SA 4.0，见 THIRD-PARTY-NOTICES.md）
        embed/model_quantized.onnx  23.1 MB   bge-small-zh 微调 + int8 量化模型（MIT）
        embed/onnxruntime.dll    16.5 MB   ONNX Runtime 1.20.1（MIT）

    已经存在且大小正确的文件会被跳过，所以本脚本是幂等的、可以反复跑。

.PARAMETER Tag
    Release 标签。默认取仓库里 pyproject/package.json 的版本号，形如 v0.3.1。

.PARAMETER Repo
    GitHub 仓库，owner/name 形式。默认 Y-ian-0729/kmp。

.PARAMETER Force
    即使本地文件已存在且大小正确，也重新下载。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

.EXAMPLE
    # 离线环境：从本地目录或内网镜像拷
    powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -LocalDir D:\kmp-assets
#>
[CmdletBinding()]
param(
    [string]$Tag,
    [string]$Repo = "Y-ian-0729/kmp",
    [string]$LocalDir,
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # 不加这句，Invoke-WebRequest 下载大文件会慢十倍

$Root = Split-Path -Parent $PSScriptRoot
$ResDir = Join-Path $Root "src-tauri\resources"
$EmbedDir = Join-Path $ResDir "embed"

# 文件清单：相对路径 → 期望字节数（用于校验下载是否完整/是否被截断）
# ⚠ 不加哈希校验是有意的：模型与词库会随版本更新，哈希要同步维护；
#   字节数已经能挡住「404 页面存成文件」「下载中断」这两类最常见的坏情况。
$Assets = @(
    @{ Path = "kmp-wn.db";                  Bytes = 38424576 }
    @{ Path = "embed\model_quantized.onnx"; Bytes = 24246418 }
    @{ Path = "embed\onnxruntime.dll";      Bytes = 17253728 }
)

function Get-RemoteVersion {
    if ($Tag) { return $Tag }
    $pkg = Join-Path $Root "package.json"
    if (Test-Path $pkg) {
        $v = (Get-Content $pkg -Raw -Encoding UTF8 | ConvertFrom-Json).version
        if ($v) { return "v$v" }
    }
    throw "无法推断版本号。请显式指定 -Tag，例如 -Tag v0.3.1"
}

function Test-NeedDownload {
    param([string]$FullPath, [int64]$Expected)
    if ($Force) { return $true }
    if (-not (Test-Path -LiteralPath $FullPath)) { return $true }
    $actual = (Get-Item -LiteralPath $FullPath).Length
    if ($actual -eq $Expected) {
        Write-Host ("  [skip] {0} 已存在且大小正确（{1:N1} MB）" -f (Split-Path $FullPath -Leaf), ($actual / 1MB)) -ForegroundColor DarkGray
        return $false
    }
    Write-Host ("  [redo] {0} 大小不符（期望 {1}，实际 {2}）" -f (Split-Path $FullPath -Leaf), $Expected, $actual) -ForegroundColor Yellow
    return $true
}

Write-Host ""
Write-Host "KMP 资源文件获取" -ForegroundColor Cyan
Write-Host "  目标目录: $ResDir"
Write-Host ""

New-Item -ItemType Directory -Path $EmbedDir -Force | Out-Null

$version = $null
if (-not $LocalDir) {
    $version = Get-RemoteVersion
    Write-Host "  Release: $Repo $version" -ForegroundColor DarkGray
    Write-Host ""
}

$failed = @()

foreach ($a in $Assets) {
    $rel = $a.Path
    $dest = Join-Path $ResDir $rel
    $leaf = Split-Path $rel -Leaf

    if (-not (Test-NeedDownload -FullPath $dest -Expected $a.Bytes)) { continue }

    $tmp = "$dest.part"
    try {
        if ($LocalDir) {
            $srcFile = Join-Path $LocalDir $leaf
            if (-not (Test-Path -LiteralPath $srcFile)) {
                throw "本地缺少文件：$srcFile"
            }
            Write-Host ("  [copy] {0}" -f $leaf)
            Copy-Item -LiteralPath $srcFile -Destination $tmp -Force
        }
        else {
            $url = "https://github.com/$Repo/releases/download/$version/$leaf"
            Write-Host ("  [get ] {0}  ({1:N1} MB)" -f $leaf, ($a.Bytes / 1MB))
            Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
        }

        $got = (Get-Item -LiteralPath $tmp).Length
        if ($got -ne $a.Bytes) {
            throw ("大小校验失败：期望 {0} 字节，实际 {1} 字节。可能是 Release 附件版本不匹配，或下载被截断。" -f $a.Bytes, $got)
        }
        Move-Item -LiteralPath $tmp -Destination $dest -Force
        Write-Host ("         ✓ {0}" -f $leaf) -ForegroundColor Green
    }
    catch {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
        Write-Host ("         ✗ {0}: {1}" -f $leaf, $_.Exception.Message) -ForegroundColor Red
        $failed += $leaf
    }
}

Write-Host ""
if ($failed.Count -gt 0) {
    Write-Host "以下文件获取失败：" -ForegroundColor Red
    $failed | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
    Write-Host ""
    Write-Host "可选办法：" -ForegroundColor Yellow
    Write-Host "  1) 确认 Release 版本：-Tag v0.3.1"
    Write-Host "  2) 离线获取：把文件放进一个目录，然后 -LocalDir <目录>"
    Write-Host "  3) 不要跳过 —— 缺文件时词库检索与语义相似度会静默关闭，其余功能仍可用。"
    Write-Host ""
    exit 1
}

Write-Host "资源文件就绪。" -ForegroundColor Green
Write-Host "接下来可以运行：pnpm tauri dev" -ForegroundColor Green
Write-Host ""
