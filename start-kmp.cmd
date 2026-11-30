@echo off
setlocal
title KMP Launcher

rem ============================================================
rem  KMP launcher: ALWAYS build to latest, then run.
rem
rem  Why this exists: several target/debug/kmp-app.exe copies used
rem  to exist across repos/worktrees with identical filenames, so
rem  there was no way to tell which one was current. This script
rem  removes the guesswork:
rem    1) builds frontend + rust (incremental, a few seconds)
rem    2) prints the git commit it just built
rem    3) launches that exact binary
rem
rem  Script text is ASCII-only on purpose: CMD/PowerShell mis-parse
rem  non-ASCII script bodies. The project path is resolved at run
rem  time via %~dp0, so nothing needs hardcoding.
rem
rem  To confirm which build is running later, any of these works:
rem    - hover the tray icon (tooltip shows the commit)
rem    - run:  src-tauri\target\debug\kmp-app.exe version
rem    - read the [BUILD] line at the top of %LOCALAPPDATA%\kmp\kmp-*.log
rem ============================================================

rem %~dp0 already ends with a backslash; this script sits in kmp-app\.
set "KMP=%~dp0"

if not exist "%KMP%src-tauri\Cargo.toml" (
  echo [ERROR] kmp-app project not found at:
  echo         %KMP%
  echo         This script must stay next to the src-tauri folder.
  pause
  exit /b 1
)

cd /d "%KMP%"
if errorlevel 1 (
  echo [ERROR] cannot enter project dir: %KMP%
  pause
  exit /b 1
)

echo ============================================================
echo  KMP launcher - building to latest, then running
echo ============================================================
echo.

echo [1/4] frontend deps ...
call pnpm install --silent
if errorlevel 1 goto fail

echo [2/4] frontend build ...
call pnpm build
if errorlevel 1 goto fail

echo [3/4] rust build (incremental) ...
rem 2026-11-13: keep build artifacts OFF the desktop / C: drive.
rem One `cargo build` of this crate tree is 10+ GB of intermediate
rem files; the repo itself is 27 MB. This used to be pinned in
rem .cargo/config.toml but `target-dir` there was never picked up
rem reliably, so set it here -- and let the launch step below read
rem the SAME variable, so build and launch cannot disagree.
set "CARGO_TARGET_DIR=D:\AI\cargo-target\kmp"
cd src-tauri
cargo build
if errorlevel 1 goto fail

set "COMMIT=unknown"
rem 2026-11-13: `--short=12` 必须加引号。不加引号时，for /f 里的 `=` 会被
rem 吃掉一段，git 收到的是残参数，直接报 `fatal: Needed a single revision`，
rem 于是 COMMIT 永远是 unknown（构建本身没失败，只是标签丢了）。
for /f %%i in ('git rev-parse "--short=12" HEAD') do set "COMMIT=%%i"

rem ------------------------------------------------------------
rem  [3.5/4] icon assets self-check  (batch A2/A3, 2026-09-27)
rem
rem  Why: the "app icon looks wrong / taskbar icon missing" bug of
rem  2026-09-27 had NO signal at all -- the SVG source was newer than
rem  the generated PNG/ICO set, i.e. they had drifted apart, and
rem  nothing ever said so.
rem  Here we only compare timestamps (cheap, no node needed): if
rem  icon.svg is NEWER than icon.ico, the assets are stale.
rem  Full colour verification lives in `pnpm icons:check`.
rem ------------------------------------------------------------
set "SVGT="
set "ICOT="
for %%i in ("%KMP%src-tauri\icons\icon.svg") do set "SVGT=%%~ti"
for %%i in ("%KMP%src-tauri\icons\icon.ico") do set "ICOT=%%~ti"
if not defined SVGT echo [WARN] icons\icon.svg not found -- run "pnpm icons" if the icon source moved.
if not defined ICOT echo [WARN] icons\icon.ico not found -- run "pnpm icons" to generate assets.
if defined SVGT if defined ICOT if "%SVGT%" GTR "%ICOT%" (
  echo [WARN] icon.svg ^(%SVGT%^) is newer than icon.ico ^(%ICOT%^).
  echo        The generated icons are STALE. Run:  pnpm icons
  echo        ^(then run tools\refresh-icon-cache.cmd if the taskbar still shows the old icon^)
)

rem ------------------------------------------------------------
rem  [4/4] locate the binary
rem
rem  2026-11-13: cargo does NOT put the exe at a fixed relative path.
rem  Two things move it:
rem    a) %CARGO_TARGET_DIR% set above  ->  exe lives outside the repo
rem    b) .cargo\config.toml pinning a cross target
rem       (this machine pins `[build] target = "x86_64-pc-windows-msvc"`)
rem       ->  an extra <triple>\ level appears under debug\
rem  The old hardcoded `target\debug\kmp-app.exe` matched neither case,
rem  so the launch step only ever said "Windows cannot find the file".
rem  Probe the real layouts in order instead of assuming one.
rem ------------------------------------------------------------
set "EXE="
for %%d in (
  "%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\debug"
  "%CARGO_TARGET_DIR%\debug"
  "target\x86_64-pc-windows-msvc\debug"
  "target\debug"
) do (
  if not defined EXE if exist "%%~d\kmp-app.exe" set "EXE=%%~d\kmp-app.exe"
)

echo [4/4] launching ...
echo.
if not defined EXE (
  echo [ERROR] kmp-app.exe not found. Looked in:
  echo         %CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\debug\kmp-app.exe
  echo         %CARGO_TARGET_DIR%\debug\kmp-app.exe
  echo         target\x86_64-pc-windows-msvc\debug\kmp-app.exe
  echo         target\debug\kmp-app.exe
  echo.
  echo         Cargo reported success, so the exe exists somewhere --
  echo         check [build] target-dir in src-tauri\.cargo\config.toml.
  echo.
  pause
  exit /b 1
)
echo   binary : %EXE%
echo   commit : %COMMIT%
echo.
start "" "%EXE%"
exit /b 0

:fail
echo.
echo ============================================================
echo  BUILD FAILED
echo ============================================================
echo.
echo  If the error mentions:
echo    failed to remove file ...kmp-app.exe
echo  then KMP is still running and the exe is locked.
echo  Close KMP completely (check the tray icon), then retry.
echo.
pause
exit /b 1
