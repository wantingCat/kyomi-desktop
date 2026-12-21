# Run the real desktop uploader against a temporary Kyomi Mobile HTTP server.
# Both projects need their usual test dependencies installed first.
param(
    [string]$MobileRoot = (Join-Path $PSScriptRoot '../../ani-jimaku'),
    [string]$Flutter = 'flutter'
)
$ErrorActionPreference = 'Stop'
$desktopCases = Join-Path $PSScriptRoot '../src-tauri/tests/fixtures/episode_identity.json'
$mobileCases = Join-Path $MobileRoot 'test/fixtures/episode_identity.json'
if ((Get-Content -LiteralPath $desktopCases -Raw -Encoding UTF8).Replace("`r", '') -cne
    (Get-Content -LiteralPath $mobileCases -Raw -Encoding UTF8).Replace("`r", '')) {
    throw 'Desktop and mobile episode identity fixtures have diverged.'
}
$manifest = Join-Path $PSScriptRoot '../src-tauri/Cargo.toml'
$artifacts = cargo test --manifest-path $manifest --lib --no-run --message-format=json-render-diagnostics |
    ForEach-Object { ConvertFrom-Json -InputObject $_ } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'kyomi_lib' -and $_.executable }
if ($LASTEXITCODE -ne 0 -or @($artifacts).Count -ne 1 -or !$artifacts.executable) {
    throw 'Could not identify the Rust library test executable.'
}

$priorBinary = $env:KYOMI_DESKTOP_TEST_BIN
$priorEdit = $env:KYOMI_TEST_EDIT
Push-Location -LiteralPath $MobileRoot
try {
    $env:KYOMI_DESKTOP_TEST_BIN = $artifacts.executable
    $env:KYOMI_TEST_EDIT = $null
    & $Flutter test --no-pub --reporter expanded test/sync_integrity_test.dart --plain-name 'Desktop resends'
    if ($LASTEXITCODE -ne 0) { throw 'Desktop to mobile transfer regression failed.' }
} finally {
    Pop-Location
    $env:KYOMI_DESKTOP_TEST_BIN = $priorBinary
    $env:KYOMI_TEST_EDIT = $priorEdit
}
