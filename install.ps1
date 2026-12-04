# FileLocksmithRS installer for Windows (Inno Setup)
#
# Install:    irm https://get.mewis.me/file-locksmith.ps1 | iex
#   (raw)     irm https://raw.githubusercontent.com/mewisme/file-locksmith/refs/heads/main/install.ps1 | iex
# Uninstall:  $env:FILELOCKSMITHRS_UNINSTALL = '1'; irm https://get.mewis.me/file-locksmith.ps1 | iex
#
# Environment:
#   FILELOCKSMITHRS_VERSION      release tag to install (default: latest)
#   FILELOCKSMITHRS_INSTALL_DIR  install location (default: chosen by the installer, %LOCALAPPDATA%\Programs\FileLocksmithRS)
#   FILELOCKSMITHRS_ALL_USERS    set to 1 for a machine-wide install (needs an elevated shell)
#   FILELOCKSMITHRS_UNINSTALL    set to 1 to uninstall instead of install
#   FILELOCKSMITHRS_NO_PROMPT    set to 1 to never show a UAC prompt (classic context menu only)
#
# Only 64-bit Windows 10 (2004) / 11 on x64 is supported; that is the only platform the release ships.
# The installer itself is silent and never prompts. Windows only enables the Windows 11 context menu entry when the
# sparse package's signing certificate is trusted machine-wide, which needs administrator approval, so after the silent
# install this script runs `FileLocksmithRSSetup.exe register` once: expect ONE UAC prompt (none from an elevated shell).
# Declining it keeps the classic menu ("Show more options") working. Set FILELOCKSMITHRS_NO_PROMPT=1 to skip that step.

$ErrorActionPreference = 'Stop'
$repo = 'mewisme/file-locksmith'
$appId = '{291D0510-0590-4F72-BD06-D5C4754DD22C}'

if ($env:FILELOCKSMITHRS_UNINSTALL -eq '1') {
  $removed = $false
  foreach ($hive in 'HKCU', 'HKLM') {
    $key = Get-ItemProperty "${hive}:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${appId}_is1" -ErrorAction SilentlyContinue
    if (-not $key) { continue }
    Write-Host "Uninstalling FileLocksmithRS $($key.DisplayVersion) from $($key.InstallLocation)..."
    $p = Start-Process -FilePath ($key.UninstallString -replace '"') -ArgumentList '/VERYSILENT', '/NORESTART' -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "uninstall failed with exit code $($p.ExitCode)" }
    Write-Host 'Removed: program files, shortcuts, PATH entry, Explorer context menu registrations (classic handler, Windows 11 package, certificate trust) and logs.'
    $removed = $true
  }
  if (-not $removed) { Write-Host 'FileLocksmithRS is not installed.' }
  return
}

if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
  throw "unsupported architecture '$([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)': only x64 is released."
}
$arch = 'amd64'

$version = $env:FILELOCKSMITHRS_VERSION
if (-not $version) { $version = (Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest").tag_name }
if ($version -notmatch '^v') { $version = "v$version" }
$ver = $version.TrimStart('v')

$url = "https://github.com/$repo/releases/download/$version/FileLocksmithRS_${ver}_windows_${arch}_setup.exe"
$exe = Join-Path $env:TEMP "FileLocksmithRS-setup-$ver.exe"
$log = Join-Path $env:TEMP 'FileLocksmithRS-setup.log'
Write-Host "Installing FileLocksmithRS $version (windows/$arch)..."
Invoke-WebRequest -Uri $url -OutFile $exe

$setupArgs = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/LOG=`"$log`"")
$setupArgs += if ($env:FILELOCKSMITHRS_ALL_USERS -eq '1') { '/ALLUSERS' } else { '/CURRENTUSER' }
if ($env:FILELOCKSMITHRS_INSTALL_DIR) { $setupArgs += "/DIR=`"$env:FILELOCKSMITHRS_INSTALL_DIR`"" }

try {
  $p = Start-Process -FilePath $exe -ArgumentList $setupArgs -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "setup failed with exit code $($p.ExitCode); see $log" }
} finally {
  Remove-Item $exe -Force -ErrorAction SilentlyContinue
}
if ($env:FILELOCKSMITHRS_NO_PROMPT -ne '1') {
  $key = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${appId}_is1", "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${appId}_is1" -ErrorAction SilentlyContinue | Select-Object -First 1
  $setupTool = if ($key) { Join-Path $key.InstallLocation 'FileLocksmithRSSetup.exe' }
  if ($setupTool -and (Test-Path $setupTool)) {
    Write-Host 'Enabling the Windows 11 context menu entry (one administrator approval may be requested)...'
    & $setupTool register --dir $key.InstallLocation.TrimEnd('\') --quiet
    if ($LASTEXITCODE -ne 0) { Write-Warning "context menu registration returned $LASTEXITCODE; the classic menu (Show more options) is still registered." }
  }
}
Write-Host "FileLocksmithRS $version installed. Restart your shell to refresh PATH, then run: FileLocksmithRSCLI --help"
