# Builds the Windows app, the plugins and the setup into dist\.
#   powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1 [-Asio] [-SkipBuild]
# -Asio: with ASIO support; needs the Steinberg SDK in src-tauri\vendor\asio_sdk (or CPAL_ASIO_DIR)
# and LLVM. -SkipBuild: only the setup, from what is already built.
# To sign: -ToSign <folder> puts there the files to be signed; -Signed <folder> takes them back, signed,
# and makes the setup (and leaves them where the plugins are zipped from).
param([switch]$Asio, [switch]$SkipBuild, [string]$TestRoot, [string]$ToSign, [string]$Signed)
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
    if ($Asio) {
        $build += @('--features', 'asio')
        $llvm = "$env:ProgramFiles\LLVM\bin"
        if (-not $env:LIBCLANG_PATH -and (Test-Path $llvm)) { $env:LIBCLANG_PATH = $llvm }
        if (-not $env:CPAL_ASIO_DIR) { $env:CPAL_ASIO_DIR = "$root\src-tauri\vendor\asio_sdk" }
        $sdk = $env:CPAL_ASIO_DIR
        if (-not (Test-Path "$sdk\common\asio.h")) { throw "ASIO SDK not found in $sdk" }
        # The SDK includes its files from its root ("host/pc/asiolist.h"): cl.exe and bindgen's clang
        # must both know it. The define lets an older clang read the headers of a newer Visual Studio.
        $env:CL = "/I`"$sdk`" $env:CL"
        $env:BINDGEN_EXTRA_CLANG_ARGS = "-I`"$($sdk -replace '\\', '/')`" -D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH"
    }
    Invoke-Checked $root 'npx.cmd' $build
    Invoke-Checked "$root\plugin" 'cargo' @('xtask', 'bundle', 'z16-plugin', '--release')
}

$makensis = @(
    (Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
) + (Get-ChildItem "$env:LOCALAPPDATA\tauri\NSIS*\makensis.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty FullName) |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $makensis) { throw 'NSIS not found: choco install nsis' }

# what goes in the setup, with the names it has while it is signed
$bundled = "$root\plugin\target\bundled"
$files = [ordered]@{
    'app.exe'  = "$root\src-tauri\target\release\sycore-z16.exe"
    'vst3.dll' = "$bundled\SY.CORE Z-16.vst3\Contents\x86_64-win\SY.CORE Z-16.vst3"
    'clap.dll' = "$bundled\SY.CORE Z-16.clap"
}
if ($Signed) {
    $Signed = (Resolve-Path $Signed).Path
    foreach ($f in $files.Keys) { Copy-Item "$Signed\$f" $files[$f] -Force }
}

New-Item -ItemType Directory -Force "$root\dist" | Out-Null
$out = "$root\dist\SYCORE-Z16-$version-windows-x64-setup.exe"
$defines = @('/V2', '/INPUTCHARSET', 'UTF8', "/DVERSION=$version")
if ($TestRoot) {
    $out = "$root\dist\test-setup.exe"
    $defines += "/DTEST_ROOT=$TestRoot"
}
if ($Signed) { $defines += "/DUNINST_IN=$Signed\uninstall.exe" }
if ($ToSign) {
    $ToSign = (New-Item -ItemType Directory -Force $ToSign).FullName
    foreach ($f in $files.Keys) { Copy-Item $files[$f] "$ToSign\$f" -Force }
    # NSIS writes the uninstaller while it makes a setup: this one is thrown away
    $out = "$root\dist\unsigned.tmp"
    $defines += "/DUNINST_OUT=$ToSign\uninstall.exe"
}
Invoke-Checked $PSScriptRoot $makensis ($defines + @("/DOUT=$out", 'windows.nsi'))
if ($ToSign) {
    Remove-Item $out
    if (-not (Test-Path "$ToSign\uninstall.exe")) { throw 'The uninstaller was not written' }
    Write-Host "To be signed: $ToSign"
} else {
    Write-Host "Created $out"
}
