<#
.SYNOPSIS
    只读核对 Windows 安装包。MSI 直接读取包内文件表，NSIS 核对生成安装程序时实际使用的文件清单。
#>
[CmdletBinding()]
param([string]$ReleaseDir)

$ErrorActionPreference = 'Stop'
$project = Join-Path (Split-Path -Parent $PSScriptRoot) 'src-tauri'
if (-not $ReleaseDir) {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $project 'target' }
    $ReleaseDir = Join-Path $target 'release'
}
$config = Get-Content -LiteralPath (Join-Path $project 'tauri.conf.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$name = "$($config.productName)_$($config.version)_x64"
$msi = Get-Item -LiteralPath (Join-Path $ReleaseDir "bundle\msi\$($name)_en-US.msi")
$setup = Get-Item -LiteralPath (Join-Path $ReleaseDir "bundle\nsis\$name-setup.exe")
$recipe = Get-Item -LiteralPath (Join-Path $ReleaseDir 'nsis\x64\installer.nsi')
$wix = Get-Item -LiteralPath (Join-Path $ReleaseDir 'wix\x64\main.wxs')
if ($msi.LastWriteTime -lt $wix.LastWriteTime -or $setup.LastWriteTime -lt $recipe.LastWriteTime) {
    throw '安装包比本次打包清单旧，请检查打包是否完成。'
}

# 0 表示只读打开，不执行安装。
$engine = New-Object -ComObject WindowsInstaller.Installer
$db = $engine.OpenDatabase($msi.FullName, 0)
$view = $db.OpenView('SELECT FileName, FileSize FROM File')
$view.Execute()
$files = @{}
try {
    while ($record = $view.Fetch()) {
        $files[($record.StringData(1) -split '\|')[-1]] = $record.IntegerData(2)
    }
}
finally { $view.Close() }

$nsis = (Get-Content -LiteralPath $recipe.FullName -Encoding UTF8 |
    Where-Object { $_ -match '^\s*(File\s+|!define MAINBINARYSRCPATH )' }) -join "`n"
if ($files.ContainsKey('kmp_e2e.exe') -or $nsis -match 'kmp_e2e\.exe') {
    throw '安装包中含有实机测试工具 kmp_e2e.exe，请检查旧的 src/bin 目录。'
}
$assets = Get-Content -LiteralPath (Join-Path $project 'tauri.release.conf.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$inputs = @((Join-Path $ReleaseDir 'kmp-app.exe'))
foreach ($asset in $assets.bundle.resources) { $inputs += Join-Path $project $asset }
foreach ($path in $inputs) {
    $file = Get-Item -LiteralPath $path
    if ($files[$file.Name] -ne $file.Length) { throw "MSI 文件缺失或大小不同 $($file.Name)" }
    if (-not $nsis.Contains($file.Name)) { throw "NSIS 清单缺少 $($file.Name)" }
}
Write-Output "通过。两种安装包的清单均包含主程序和 $($assets.bundle.resources.Count) 项资源，均不含实机测试工具。"
$msi, $setup | Select-Object Name, Length, LastWriteTime
