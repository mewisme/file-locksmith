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
#
# Only 64-bit Windows 10 (2004) / 11 on x64 is supported; that is the only platform the release ships.
# This install is silent and never shows a UAC prompt. Windows requires the sparse package's signing certificate to be
# trusted machine-wide before it enables the Windows 11 context menu entry, so that entry is only registered when this
# shell is elevated (e.g. with FILELOCKSMITHRS_ALL_USERS=1); otherwise the classic menu is registered. Later, run once:
#   FileLocksmithRSSetup.exe register --dir <install dir>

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
Write-Host "FileLocksmithRS $version installed. Restart your shell to refresh PATH, then run: FileLocksmithRSCLI --help"
