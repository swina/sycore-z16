# Builds the Windows app, the plugins and the setup into dist\.
#   powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1 [-Asio] [-SkipBuild]
# -Asio: with ASIO support (Steinberg SDK in CPAL_ASIO_DIR; distributing it needs Steinberg's
# agreement or the GPL v3). -SkipBuild: only the setup, from what is already built.
param([switch]$Asio, [switch]$SkipBuild, [string]$TestRoot)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$version = (Get-Content "$root\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version

function Invoke-Checked([string]$dir, [string]$exe, [string[]]$arguments) {
    Push-Location $dir
    try {
        & $exe @arguments
        if ($LASTEXITCODE -ne 0) { throw "$exe $arguments failed ($LASTEXITCODE)" }
    } finally { Pop-Location }
}

if (-not $SkipBuild) {
    $build = @('--yes', '@tauri-apps/cli@2', 'build', '--no-bundle')
    if ($Asio) { $build += @('--features', 'asio') }
    Invoke-Checked $root 'npx.cmd' $build
    Invoke-Checked "$root\plugin" 'cargo' @('xtask', 'bundle', 'z16-plugin', '--release')
}

$makensis = @(
    (Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
) + (Get-ChildItem "$env:LOCALAPPDATA\tauri\NSIS*\makensis.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty FullName) |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $makensis) { throw 'NSIS not found: choco install nsis' }

New-Item -ItemType Directory -Force "$root\dist" | Out-Null
$suffix = if ($Asio) { '-asio' } else { '' }
$out = "$root\dist\SYCORE-Z16-$version-windows-x64$suffix-setup.exe"
$defines = @('/V2', '/INPUTCHARSET', 'UTF8', "/DVERSION=$version")
if ($TestRoot) {
    $out = "$root\dist\test-setup.exe"
    $defines += "/DTEST_ROOT=$TestRoot"
}
Invoke-Checked $PSScriptRoot $makensis ($defines + @("/DOUT=$out", 'windows.nsi'))
Write-Host "Created $out"
