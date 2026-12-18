# Builds rterm in release mode and packages it as dist\rterm-setup-<version>.exe.
# Requires Inno Setup 6:  winget install JRSoftware.InnoSetup
# Native tools write progress to stderr; check exit codes instead of failing on it.
$ErrorActionPreference = 'Continue'
Set-Location $PSScriptRoot

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 not found. Install it with: winget install JRSoftware.InnoSetup" }

& $iscc "/DAppVersion=$version" installer\rterm.iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }

Get-Item "dist\rterm-setup-$version.exe"
