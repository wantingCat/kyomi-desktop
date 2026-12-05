#Requires -Version 5.1
<#
.SYNOPSIS
  Installs MSYS2 UCRT64 and all native C++20 / Qt6 / libmpv / MeCab dependencies required
  to compile `kyomi-player` on Windows.
#>
[CmdletBinding()]
param(
  [string]$MsysRoot = "C:\msys64"
)

$ErrorActionPreference = "Stop"

Write-Host "==> Checking MSYS2 installation at $MsysRoot..." -ForegroundColor Cyan

if (-not (Test-Path "$MsysRoot\usr\bin\pacman.exe")) {
  Write-Host "==> MSYS2 not found at $MsysRoot. Installing MSYS2.MSYS2 via winget..." -ForegroundColor Yellow
  if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    throw "MSYS2 is not installed at $MsysRoot and 'winget' is unavailable. Install MSYS2 from https://www.msys2.org/ and re-run this script."
  }
  & winget install --id MSYS2.MSYS2 --exact --silent --accept-package-agreements --accept-source-agreements
  if (-not (Test-Path "$MsysRoot\usr\bin\pacman.exe")) {
    throw "MSYS2 installation did not create $MsysRoot\usr\bin\pacman.exe."
  }
}

$bash = "$MsysRoot\usr\bin\bash.exe"

Write-Host "==> Initializing and updating MSYS2 package databases..." -ForegroundColor Cyan
& $bash -lc "pacman -Sy --noconfirm"

$packages = @(
  "git",
  "mingw-w64-ucrt-x86_64-gcc",
  "mingw-w64-ucrt-x86_64-cmake",
  "mingw-w64-ucrt-x86_64-ninja",
  "mingw-w64-ucrt-x86_64-pkgconf",
  "mingw-w64-ucrt-x86_64-python",
  "mingw-w64-ucrt-x86_64-qt6-base",
  "mingw-w64-ucrt-x86_64-qt6-declarative",
  "mingw-w64-ucrt-x86_64-qt6-svg",
  "mingw-w64-ucrt-x86_64-qt6-tools",
  "mingw-w64-ucrt-x86_64-mpv",
  "mingw-w64-ucrt-x86_64-sqlite3",
  "mingw-w64-ucrt-x86_64-json-c",
  "mingw-w64-ucrt-x86_64-libzip",
  "mingw-w64-ucrt-x86_64-mecab"
)

$pkgList = $packages -join " "
Write-Host "==> Installing UCRT64 dependencies for kyomi-player..." -ForegroundColor Cyan
& $bash -lc "pacman -S --needed --noconfirm $pkgList"
if ($LASTEXITCODE -ne 0) {
  throw "MSYS2 pacman package installation failed with exit code $LASTEXITCODE."
}

Write-Host "==> MSYS2 UCRT64 toolchain ready for scripts/build-player.ps1!" -ForegroundColor Green
