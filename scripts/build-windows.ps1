# Builds Kairo on this Windows PC, with the same settings as the release build
# (.github/workflows/release-desktop.yml), so you can test without a release.
#
#   .\scripts\build-windows.ps1              build and start Kairo
#   .\scripts\build-windows.ps1 -Installer   build the setup .exe instead
#   .\scripts\build-windows.ps1 -NoRun       build only
#
# If PowerShell refuses to run it:
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
param([switch]$Installer, [switch]$NoRun)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

# Find tools that were installed after this terminal was opened.
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:APPDATA\npm;$env:ProgramFiles\CMake\bin;$env:Path"

$missing = @()
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $missing += 'Rust:            winget install Rustlang.Rustup' }
if (-not (Get-Command pnpm -ErrorAction SilentlyContinue)) { $missing += 'pnpm:            npm install -g pnpm@10.31.0' }
if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) { $missing += 'CMake:           winget install Kitware.CMake' }
if (-not $env:LIBCLANG_PATH) { $env:LIBCLANG_PATH = "$env:ProgramFiles\LLVM\bin" }
if (-not (Test-Path "$env:LIBCLANG_PATH\libclang.dll")) { $missing += 'LLVM:            winget install LLVM.LLVM' }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = if (Test-Path $vswhere) { & $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath }
if (-not $vs) { $missing += 'C++ Build Tools: winget install Microsoft.VisualStudio.2022.BuildTools (choose "Desktop development with C++")' }
if ($missing) {
    Write-Host "These tools are missing:`n  $($missing -join "`n  ")" -ForegroundColor Red
    exit 1
}

# Windows can't replace this build while it is running. (An installed Kairo is
# another file, so it may stay open while we build.)
$exe = Join-Path (Get-Location) 'target\release\kairo-desktop.exe'
if (Get-Process kairo-desktop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    Write-Host 'Kairo is running. Quit it first (tray icon > Quit Kairo), then run this again.' -ForegroundColor Yellow
    exit 1
}

# Keep these in step with release-desktop.yml, which explains them.
$env:GGML_NATIVE = 'OFF'
$env:CMAKE_C_FLAGS_RELEASE = '/MD /O2 /Ob2 /DNDEBUG'
$env:CMAKE_CXX_FLAGS_RELEASE = '/MD /O2 /Ob2 /DNDEBUG /EHsc'
# Each compiler job can need 1-2 GB of memory.
if (-not $env:CARGO_BUILD_JOBS) {
    $gb = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB
    $env:CARGO_BUILD_JOBS = [string][math]::Max(1, [math]::Min([Environment]::ProcessorCount, [math]::Floor($gb / 2)))
}

pnpm install --frozen-lockfile
if ($LASTEXITCODE) { exit $LASTEXITCODE }

if ($Installer) {
    pnpm --filter '@kairo/desktop' tauri build --bundles nsis
} else {
    pnpm --filter '@kairo/desktop' tauri build --no-bundle
}
if ($LASTEXITCODE) { exit $LASTEXITCODE }

if ($Installer) {
    $setup = Get-ChildItem 'target\release\bundle\nsis\*-setup.exe' | Sort-Object LastWriteTime | Select-Object -Last 1
    Write-Host "`nInstaller: $($setup.FullName)" -ForegroundColor Green
} else {
    Write-Host "`nBuilt: $exe" -ForegroundColor Green
    if ($NoRun) { exit 0 }
    # Only one Kairo runs at a time: a second one just brings up the first.
    if (Get-Process kairo-desktop -ErrorAction SilentlyContinue) {
        Write-Host 'Another Kairo is running. Quit it (tray icon > Quit Kairo), then start the file above.' -ForegroundColor Yellow
    } else {
        Start-Process $exe
    }
}
