<#
 Writes the CHANGELOG.md section of a version to a file, for use as the GitHub release notes.

   powershell -File packaging\release-notes.ps1 -Version 0.1.2 -Out dist\release-notes.md

 Fails when the section is missing or empty, so a release cannot be published without a changelog entry.
#>
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$version = $Version.TrimStart('v')
$lines = Get-Content "$PSScriptRoot\..\CHANGELOG.md"
$start = -1
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match "^## \[$([regex]::Escape($version))\]") { $start = $i + 1; break }
}
if ($start -lt 0) { throw "CHANGELOG.md has no '## [$version]' section" }
$body = @()
for ($i = $start; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match '^## \[' -or $lines[$i] -match '^\[[^\]]+\]: ') { break }
    $body += $lines[$i]
}
$text = ($body -join "`n").Trim()
if (-not $text) { throw "the '## [$version]' section of CHANGELOG.md is empty" }
New-Item -ItemType Directory (Split-Path -Parent $Out) -Force | Out-Null
Set-Content -Path $Out -Value $text -Encoding utf8
Write-Host "Wrote release notes for $version to $Out"
