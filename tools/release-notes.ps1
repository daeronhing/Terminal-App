# Writes one version's section of CHANGELOG.md to a file, for the GitHub release.
# Fails if the version has no entry, so a release never goes out without notes.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'

$changelog = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\CHANGELOG.md')) -replace "`r`n", "`n"
$heading = '(?m)^## \[' + [regex]::Escape($Version) + '\][^\n]*\n'
$match = [regex]::Match($changelog, $heading + '(?s)(.*?)(?=^## \[|^\[[^\]]+\]: |\z)')
$notes = $match.Groups[1].Value.Trim()
if (-not $notes) { throw "CHANGELOG.md has no entry for $Version" }

$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
[IO.File]::WriteAllText($path, "$notes`n")
