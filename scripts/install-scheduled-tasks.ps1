# KMP 应用内计划任务一键安装/卸载（批次3 P1-B kmp-cli 就绪后启用）
# 说明：三枚任务复用 `kmp-app.exe <子命令>` 无头入口，不启动 GUI。
#   · 每日复习提醒  21:00  → stats（到期卡数，写日志）
#   · 每日自动导出  23:30  → export（默认导出目录 %LOCALAPPDATA%\kmp\export）
#   · 每周织网      周日 22:00 → batch-suggest（offline 语义建议增量）
# 用法（管理员 PowerShell）：
#   powershell -ExecutionPolicy Bypass -File .\install-scheduled-tasks.ps1        # 安装
#   powershell -ExecutionPolicy Bypass -File .\install-scheduled-tasks.ps1 -Uninstall  # 卸载

param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'
$bin = Join-Path $PSScriptRoot '..\src-tauri\target\debug\kmp-app.exe'
if (-not (Test-Path $bin)) {
    Write-Warning "未找到 $bin —— 请先 cargo build（或使用正式构建产物并改本脚本路径）。"
    exit 1
}

$tasks = @(
    @{ Name = 'KMP_DailyReview';  Trigger = '/sc DAILY /st 21:00';      Args = 'stats' },
    @{ Name = 'KMP_DailyExport';  Trigger = '/sc DAILY /st 23:30';      Args = 'export' },
    @{ Name = 'KMP_WeeklyWeave';  Trigger = '/sc WEEKLY /d SUN /st 22:00'; Args = 'batch-suggest' }
)

if ($Uninstall) {
    foreach ($t in $tasks) {
        schtasks /Delete /TN $t.Name /F 2>$null | Out-Null
        Write-Host "已删除任务：$($t.Name)"
    }
    exit 0
}

foreach ($t in $tasks) {
    schtasks /Create /TN $t.Name $t.Trigger "/TR `"$bin $($t.Args)`"" /F | Out-Null
    Write-Host "已创建任务：$($t.Name) → $($t.Args)"
}

Write-Host ''
Write-Host '全部就绪。卸载：本脚本加 -Uninstall。'
Write-Host '注意：导出目录默认 %LOCALAPPDATA%\kmp\export；如需指定目录请手动编辑任务动作。'