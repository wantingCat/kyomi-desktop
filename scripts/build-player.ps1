#Requires -Version 5.1
<#
.SYNOPSIS
    Builds the bundled `kyomi-player` (Tokyo Night Memento fork) with MSYS2 UCRT64
    and stages `kyomi-player.exe` + runtime DLLs + Qt6 QML plugins + MeCab IPAdic
    into `src-tauri/bin/kyomi-player/` for Tauri packaging.
#>
param(
    [string]$MsysRoot = 'C:\msys64',
    [switch]$Clean,
    [switch]$UseMsysMpv
)

$ErrorActionPreference = 'Stop'

$RepoRoot  = Split-Path -Parent $PSScriptRoot
$PlayerSrc = Join-Path $RepoRoot 'kyomi-player'
$BuildDir  = Join-Path $PlayerSrc 'build'
$StageDir  = Join-Path $RepoRoot 'src-tauri\bin\kyomi-player'
$StaticMpvCache = Join-Path $BuildDir 'mpv-static'
$StaticMpvUrl   = 'https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261208/mpv-dev-x86_64-20261208-git-afd386480c.7z'
$StaticMpvSha256 = 'd538b2fa4cb23cccbc8cacba2971c6d44ce3b04087503a72ea9eaf3a8fec256d'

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
[System.IO.File]::WriteAllText(
    (Join-Path $StageDir 'placeholder.txt'),
    "Bundled kyomi-player staging directory placeholder for tauri-build resource globbing.`n",
    [System.Text.UTF8Encoding]::new($false)
)

$StagedExe = Join-Path $StageDir 'kyomi-player.exe'
Copy-Item -Force $BuiltExe $StagedExe

$StaticMpvDll = Join-Path $StaticMpvCache 'libmpv-2.dll'
$UsingStaticMpv = $false
if (-not $UseMsysMpv) {
    if (-not (Test-Path $StaticMpvDll)) {
        try {
            Write-Host "==> Downloading self-contained static libmpv-2.dll (replaces ~148 MSYS2 FFmpeg DLLs)..."
            New-Item -ItemType Directory -Force -Path $StaticMpvCache | Out-Null
            $ArchivePath = Join-Path $StaticMpvCache 'mpv-dev.7z'
            $PrevProgress = $ProgressPreference
            $ProgressPreference = 'SilentlyContinue'
            try {
                Invoke-WebRequest -Uri $StaticMpvUrl -OutFile $ArchivePath -UseBasicParsing
            }
            finally {
                $ProgressPreference = $PrevProgress
            }
            $ActualHash = (Get-FileHash -Algorithm SHA256 -Path $ArchivePath).Hash.ToLowerInvariant()
            if ($ActualHash -ne $StaticMpvSha256) {
                Remove-Item -Force $ArchivePath -ErrorAction SilentlyContinue
                throw "SHA256 mismatch for static libmpv archive (expected $StaticMpvSha256, got $ActualHash)"
            }
            # Explicitly use Windows built-in bsdtar (System32\tar.exe) rather than MSYS2 GNU tar on PATH,
            # because GNU tar rejects Windows drive-letter paths ("C:\...") and cannot extract .7z archives.
            $WinTar = Join-Path $env:SystemRoot 'System32\tar.exe'
            if (-not (Test-Path $WinTar)) {
                throw "Windows bsdtar not found at $WinTar"
            }
            & $WinTar -xf $ArchivePath -C $StaticMpvCache libmpv-2.dll
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path $StaticMpvDll)) {
                throw "Failed to extract libmpv-2.dll from $ArchivePath (exit code $LASTEXITCODE)"
            }
            Remove-Item -Force $ArchivePath -ErrorAction SilentlyContinue
        }
        catch {
            Write-Warning "Could not fetch static libmpv-2.dll ($($_.Exception.Message)); falling back to MSYS2 libmpv."
        }
    }
    if (Test-Path $StaticMpvDll) {
        Copy-Item -Force $StaticMpvDll (Join-Path $StageDir 'libmpv-2.dll')
        $UsingStaticMpv = $true
        Write-Host "    Using self-contained static libmpv-2.dll"
    }
}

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
# Put $StageDir first so mingw-bundledlls.py inspects our static libmpv-2.dll (0 MSYS2 deps)
# instead of pulling in ~148 dynamic MSYS2 FFmpeg/encoder/media DLLs.
$env:MINGW_BUNDLEDLLS_SEARCH_PATH = "$StageDir;$UcrtBin"
$BundleScript = Join-Path $PlayerSrc 'windows\mingw-bundledlls.py'
& (Join-Path $UcrtBin 'python3.exe') $BundleScript --copy $StagedExe
if ($LASTEXITCODE -ne 0) {
    throw "mingw-bundledlls.py failed with exit code $LASTEXITCODE"
}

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
# Put $StageDir first on PATH so MSYS2 windeployqt inspects our static libmpv-2.dll
# instead of $UcrtBin\libmpv-2.dll.
$SavedPath = $env:PATH
$env:PATH = "$StageDir;$SavedPath"
try {
    & $WinDeployQt --no-opengl-sw --no-system-d3d-compiler --qmldir $QmlSrcDir $StagedExe
    if ($LASTEXITCODE -ne 0) {
        throw "windeployqt failed with exit code $LASTEXITCODE"
    }
}
finally {
    $env:PATH = $SavedPath
}

Write-Host "==> Pruning unused Qt styles, debug QML tooling, and unreachable root DLLs..."
$PrunePaths = @(
    'Qt6QuickControls2Imagine.dll',
    'Qt6QuickControls2ImagineStyleImpl.dll',
    'Qt6QuickControls2Material.dll',
    'Qt6QuickControls2MaterialStyleImpl.dll',
    'Qt6QuickControls2Universal.dll',
    'Qt6QuickControls2UniversalStyleImpl.dll',
    'Qt6QuickControls2Windows.dll',
    'Qt6QuickControls2WindowsStyleImpl.dll',
    'Qt6QuickNativeStyle.dll',
    'qmltooling',
    'generic',
    'networkinformation\qglib.dll',
    'qml\QtQuick\Controls\Imagine',
    'qml\QtQuick\Controls\Material',
    'qml\QtQuick\Controls\Universal',
    'qml\QtQuick\Controls\Windows',
    'qml\QtQuick\Controls\Native',
    'qml\QtQuick\NativeStyle'
)
foreach ($rel in $PrunePaths) {
    $target = Join-Path $StageDir $rel
    if (Test-Path $target) {
        Remove-Item -Recurse -Force $target -ErrorAction SilentlyContinue
    }
}

# Remove any root DLL that is unreachable from kyomi-player.exe or any kept Qt plugin DLL.
# This strips all ~135 orphaned MSYS2 FFmpeg/encoder/media DLLs that MSYS2 windeployqt may
# copy when scanning PATH, while guaranteeing every actually-imported DLL (like Qt6OpenGL.dll) stays.
$PrunePy = @'
import os, subprocess, sys
stage_dir = os.path.abspath(sys.argv[1])
objdump = sys.argv[2]
root_dlls = {f.lower(): os.path.join(stage_dir, f) for f in os.listdir(stage_dir) if f.lower().endswith('.dll')}
roots = [os.path.join(stage_dir, 'kyomi-player.exe')]
for dirpath, _, filenames in os.walk(stage_dir):
    if os.path.abspath(dirpath) == stage_dir:
        continue
    for fn in filenames:
        if fn.lower().endswith('.dll'):
            roots.append(os.path.join(dirpath, fn))

visited = set()
queue = list(roots)
reachable = set()
while queue:
    cur = queue.pop()
    key = os.path.abspath(cur).lower()
    if key in visited:
        continue
    visited.add(key)
    try:
        out = subprocess.check_output([objdump, '-p', cur], stderr=subprocess.DEVNULL).decode('utf-8', 'replace')
    except Exception:
        continue
    for line in out.splitlines():
        if line.startswith('\tDLL Name: '):
            dep = line.split('DLL Name: ', 1)[1].strip().lower()
            if dep in root_dlls and dep not in reachable:
                reachable.add(dep)
                queue.append(root_dlls[dep])

removed = 0
for name_l, path in root_dlls.items():
    if name_l not in reachable:
        try:
            os.remove(path)
            removed += 1
        except OSError:
            pass
print(f"    Reachable root DLLs: {len(reachable)}, pruned unreachable: {removed}")
'@
$PrunePy | & (Join-Path $UcrtBin 'python3.exe') - $StageDir (Join-Path $UcrtBin 'objdump.exe')
if ($LASTEXITCODE -ne 0) {
    throw "DLL reachability prune failed with exit code $LASTEXITCODE"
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

Write-Host "==> Smoke-testing staged kyomi-player.exe (--version & --warmup)..."
$psiVer = [System.Diagnostics.ProcessStartInfo]::new($StagedExe, '--version')
$psiVer.UseShellExecute = $false
$psiVer.RedirectStandardOutput = $true
$pVer = [System.Diagnostics.Process]::Start($psiVer)
$VersionOut = $pVer.StandardOutput.ReadToEnd().Trim()
if (-not $pVer.WaitForExit(15000)) {
    $pVer.Kill()
    throw "kyomi-player.exe --version timed out (possible missing DLL)"
}
if ($pVer.ExitCode -ne 0) {
    throw "kyomi-player.exe --version exited with code $($pVer.ExitCode)"
}
if (-not $VersionOut) {
    throw "kyomi-player.exe --version produced empty output"
}
Write-Host "    $VersionOut"

$psiWarm = [System.Diagnostics.ProcessStartInfo]::new($StagedExe, '--warmup')
$psiWarm.UseShellExecute = $false
$pWarm = [System.Diagnostics.Process]::Start($psiWarm)
if (-not $pWarm.WaitForExit(20000)) {
    $pWarm.Kill()
    throw "kyomi-player.exe --warmup timed out (possible missing DLL)"
}
if ($pWarm.ExitCode -ne 0) {
    throw "kyomi-player.exe --warmup exited with code $($pWarm.ExitCode)"
}
$StagedDlls = Get-ChildItem $StageDir -Filter '*.dll'
$StagedAll  = Get-ChildItem $StageDir -Recurse -File
Write-Host ("==> kyomi-player staged cleanly at {0} ({1} root DLLs, {2} total files, {3:N1} MB, staticMpv={4})" -f `
    $StageDir, $StagedDlls.Count, $StagedAll.Count, (($StagedAll | Measure-Object Length -Sum).Sum / 1MB), $UsingStaticMpv)
