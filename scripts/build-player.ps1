#Requires -Version 5.1
<#
.SYNOPSIS
    Builds the bundled `kyomi-player` (Tokyo Night Memento fork) with MSYS2 UCRT64
    and stages `kyomi-player.exe` + runtime DLLs + Qt6 QML plugins + MeCab IPAdic
    into `src-tauri/bin/kyomi-player/` for Tauri packaging.
#>
param(
    [string]$MsysRoot = 'C:\msys64',
    [switch]$Clean
)

$ErrorActionPreference = 'Stop'

$RepoRoot  = Split-Path -Parent $PSScriptRoot
$PlayerSrc = Join-Path $RepoRoot 'kyomi-player'
$BuildDir  = Join-Path $PlayerSrc 'build'
$StageDir  = Join-Path $RepoRoot 'src-tauri\bin\kyomi-player'

$UcrtBin   = Join-Path $MsysRoot 'ucrt64\bin'
$QtTools   = Join-Path $MsysRoot 'ucrt64\share\qt6\bin'
$UsrBin    = Join-Path $MsysRoot 'usr\bin'

if (-not (Test-Path (Join-Path $UcrtBin 'cmake.exe'))) {
    throw "MSYS2 UCRT64 cmake.exe not found at $UcrtBin. Run scripts\setup-msys2.ps1 first."
}

$env:PATH = "$UcrtBin;$QtTools;$UsrBin;$env:PATH"
$env:MINGW_BUNDLEDLLS_SEARCH_PATH = $UcrtBin

if ($Clean -and (Test-Path $BuildDir)) {
    Write-Host "==> Cleaning $BuildDir..."
    Remove-Item -Recurse -Force $BuildDir
}
New-Item -ItemType Directory -Force -Path $BuildDir | Out-Null

Write-Host "==> Configuring kyomi-player (CMake + Ninja, Release, OCR=OFF, MeCab=ON)..."
Push-Location $BuildDir
try {
    & (Join-Path $UcrtBin 'cmake.exe') `
        -G Ninja `
        -DCMAKE_BUILD_TYPE=Release `
        -DMEMENTO_RELEASE_BUILD=ON `
        -DMEMENTO_OCR_SUPPORT=OFF `
        -DMEMENTO_MECAB_SUPPORT=ON `
        -DMEMENTO_WIN32_EXECUTABLE=ON `
        ..
    if ($LASTEXITCODE -ne 0) {
        throw "CMake configuration failed with exit code $LASTEXITCODE"
    }

    Write-Host "==> Compiling kyomi-player..."
    & (Join-Path $UcrtBin 'cmake.exe') --build . --parallel
    if ($LASTEXITCODE -ne 0) {
        throw "CMake build failed with exit code $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

$BuiltExeCandidates = @(
    (Join-Path $BuildDir 'src\kyomi-player.exe'),
    (Join-Path $BuildDir 'kyomi-player.exe')
)
$BuiltExe = $BuiltExeCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $BuiltExe) {
    throw "Could not find compiled kyomi-player.exe under $BuildDir"
}

Write-Host "==> Staging kyomi-player bundle into $StageDir..."
if (Test-Path $StageDir) {
    Remove-Item -Recurse -Force $StageDir
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
Set-Content -Path (Join-Path $StageDir 'placeholder.txt') -Value 'Bundled kyomi-player staging directory placeholder for tauri-build resource globbing.' -Encoding UTF8

$StagedExe = Join-Path $StageDir 'kyomi-player.exe'
Copy-Item -Force $BuiltExe $StagedExe

$TransCandidates = @(
    (Join-Path $BuildDir 'src\translations'),
    (Join-Path $BuildDir 'translations')
)
$BuiltTrans = $TransCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($BuiltTrans) {
    Copy-Item -Recurse -Force $BuiltTrans (Join-Path $StageDir 'translations')
}

$DicDir = Join-Path $PlayerSrc 'dic'
if (Test-Path $DicDir) {
    Copy-Item -Recurse -Force $DicDir (Join-Path $StageDir 'dic')
}

Write-Host "==> Bundling MinGW / libmpv / MeCab / SQLite / libzip runtime DLLs..."
$BundleScript = Join-Path $PlayerSrc 'windows\mingw-bundledlls.py'
& (Join-Path $UcrtBin 'python3.exe') $BundleScript --copy $StagedExe
if ($LASTEXITCODE -ne 0) {
    throw "mingw-bundledlls.py failed with exit code $LASTEXITCODE"
}

Get-ChildItem -Path $UcrtBin -Filter 'libssl-*.dll' -ErrorAction SilentlyContinue |
    ForEach-Object { Copy-Item -Force $_.FullName $StageDir }
Get-ChildItem -Path $UcrtBin -Filter 'libcrypto-*.dll' -ErrorAction SilentlyContinue |
    ForEach-Object { Copy-Item -Force $_.FullName $StageDir }

Write-Host "==> Running windeployqt for Qt6 QML & QuickControls2 modules..."
$WinDeployQt = @(
    (Join-Path $UcrtBin 'windeployqt6.exe'),
    (Join-Path $QtTools 'windeployqt6.exe'),
    (Join-Path $UcrtBin 'windeployqt.exe'),
    (Join-Path $QtTools 'windeployqt.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $WinDeployQt) {
    throw "windeployqt6.exe / windeployqt.exe not found in $UcrtBin or $QtTools"
}

$QmlSrcDir = Join-Path $PlayerSrc 'src\qml'
& $WinDeployQt --qmldir $QmlSrcDir $StagedExe
if ($LASTEXITCODE -ne 0) {
    throw "windeployqt failed with exit code $LASTEXITCODE"
}

foreach ($reqDll in @('libgcc_s_seh-1.dll', 'libstdc++-6.dll', 'libmpv-2.dll')) {
    $dllPath = Join-Path $StageDir $reqDll
    if (-not (Test-Path $dllPath)) {
        $fallback = Join-Path $UcrtBin $reqDll
        if (Test-Path $fallback) {
            Copy-Item -Force $fallback $StageDir
        }
        else {
            throw "Missing required runtime dependency in staged player: $reqDll"
        }
    }
}

Write-Host "==> Smoke-testing staged kyomi-player.exe --version..."
$VersionOut = & $StagedExe --version
if ($LASTEXITCODE -ne 0) {
    throw "kyomi-player.exe --version exited with code $LASTEXITCODE"
}
Write-Host "    $VersionOut"
Write-Host "==> kyomi-player staged cleanly at $StageDir"
