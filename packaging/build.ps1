<#
 Builds the release artifacts in dist\ (the version comes from Cargo.toml):
   FileLocksmithRS-<ver>-x64\                         the bundle
   FileLocksmithRS_<ver>_windows_amd64.zip            the bundle, zipped (portable; run FileLocksmithRSSetup.exe)
   FileLocksmithRS_<ver>_windows_amd64_setup.exe      Inno Setup installer (needs ISCC.exe; -SkipInstaller to omit)

   powershell -ExecutionPolicy Bypass -File packaging\build.ps1 [-SkipBuild] [-SkipInstaller]

 The sparse MSIX is signed with a self-signed certificate that is created once and kept in
 %LOCALAPPDATA%\FileLocksmithRS\signing (private key never leaves the build machine; only the
 public signing.cer ships). Windows requires that certificate to be trusted machine-wide before it
 deploys the package - the installer does this in a single elevated step.
#>
param([switch]$SkipBuild, [switch]$SkipInstaller)
$ErrorActionPreference = 'Stop'
# A pwsh-style PSModulePath breaks the built-in PKI cmdlets in Windows PowerShell.
$env:PSModulePath = "$env:SystemRoot\system32\WindowsPowerShell\v1.0\Modules"

$root = Resolve-Path "$PSScriptRoot\.."
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$ver4 = "$version.0"
$name = "FileLocksmithRS-$version-x64"
$dist = "$root\dist\$name"
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory | Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } | Sort-Object Name -Descending | Select-Object -First 1
if (-not $sdk) { throw 'Windows SDK (makeappx/signtool) not found' }
$sdkbin = "$($sdk.FullName)\x64"

if (-not $SkipBuild) {
    Push-Location $root
    cargo build --release -p locksmith-cli -p locksmith-ui -p locksmith-shell -p locksmith-setup
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    Pop-Location
}

Remove-Item "$root\dist\FileLocksmithRS_${version}_windows_amd64*" -Force -ErrorAction SilentlyContinue
Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dist | Out-Null
foreach ($f in 'FileLocksmithRSCLI.exe','FileLocksmithRS.exe','filelocksmithrs_shell.dll','FileLocksmithRSSetup.exe') {
    Copy-Item "$root\target\release\$f" $dist
}
Copy-Item "$root\LICENSE","$root\NOTICE.md" $dist

# --- signing certificate (created once) ---
$signDir = "$env:LOCALAPPDATA\FileLocksmithRS\signing"
New-Item -ItemType Directory $signDir -Force | Out-Null
$pfx = "$signDir\FileLocksmithRS.pfx"; $cer = "$signDir\FileLocksmithRS.cer"
$pw = ConvertTo-SecureString -String 'filelocksmithrs' -Force -AsPlainText
if (-not (Test-Path $pfx)) {
    $cert = New-SelfSignedCertificate -Type Custom -Subject 'CN=FileLocksmithRS' -KeyUsage DigitalSignature `
        -FriendlyName 'FileLocksmithRS package signing' -CertStoreLocation 'Cert:\CurrentUser\My' `
        -NotAfter (Get-Date).AddYears(10) -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3','2.5.29.19={text}')
    Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $pw | Out-Null
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)"
}
Copy-Item $cer "$dist\signing.cer"

# --- sparse MSIX ---
$stage = "$root\target\pkg-stage"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory "$stage\Assets" | Out-Null
(Get-Content "$root\packaging\AppxManifest.xml" -Raw).Replace('@VERSION@', $ver4) | Set-Content "$stage\AppxManifest.xml" -Encoding utf8
Copy-Item "$root\packaging\assets\Square44x44Logo.png","$root\packaging\assets\Square150x150Logo.png","$root\packaging\assets\StoreLogo.png" "$stage\Assets"
& "$sdkbin\makeappx.exe" pack /d $stage /p "$dist\sparse.msix" /nv /o | Out-Null
if ($LASTEXITCODE) { throw 'makeappx failed' }
& "$sdkbin\signtool.exe" sign /fd SHA256 /f $pfx /p 'filelocksmithrs' "$dist\sparse.msix" | Out-Null
if ($LASTEXITCODE) { throw 'signtool failed' }

@"
FileLocksmithRS $version

Install (per user, no administrator needed except one optional prompt):
    FileLocksmithRSSetup.exe            (or: FileLocksmithRSSetup.exe install [--add-to-path])
(The FileLocksmithRS_<ver>_windows_amd64_setup.exe installer is the recommended way to install.)
The one UAC prompt trusts the package certificate so the Windows 11 modern context menu can load.
Declining it keeps the classic menu ("Show more options" / Windows 10) fully working.

Uninstall: Settings > Apps, or  FileLocksmithRSSetup.exe uninstall

Command line:  FileLocksmithRSCLI.exe --help
"@ | Set-Content "$dist\README.txt" -Encoding utf8

$zip = "$root\dist\FileLocksmithRS_${version}_windows_amd64.zip"
Compress-Archive -Path "$dist\*" -DestinationPath $zip -Force
Write-Host "Built $dist"

if (-not $SkipInstaller) {
    $iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
    if (-not $iscc) {
        $iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
            Where-Object { Test-Path $_ } | Select-Object -First 1
    }
    if (-not $iscc) { throw 'ISCC.exe (Inno Setup 6) not found: install it (winget install JRSoftware.InnoSetup) or pass -SkipInstaller' }
    & $iscc "/DVersion=$version" "/DArch=amd64" "/DSourceDir=$dist" /Q "$root\packaging\FileLocksmithRS.iss"
    if ($LASTEXITCODE) { throw 'ISCC failed' }
}
Get-ChildItem $dist | Select-Object Name, Length | Format-Table -AutoSize
