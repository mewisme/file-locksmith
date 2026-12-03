<#
 Builds the release bundle: dist\FileLocksmithRS-<version>-x64\ (+ .zip)

   powershell -ExecutionPolicy Bypass -File packaging\build.ps1 [-SkipBuild]

 The sparse MSIX is signed with a self-signed certificate that is created once and kept in
 %LOCALAPPDATA%\FileLocksmithRS\signing (private key never leaves the build machine; only the
 public signing.cer ships). Windows requires that certificate to be trusted machine-wide before it
 deploys the package - the installer does this in a single elevated step.
#>
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
# A pwsh-style PSModulePath breaks the built-in PKI cmdlets in Windows PowerShell.
$env:PSModulePath = "$env:SystemRoot\system32\WindowsPowerShell\v1.0\Modules"

$root = Resolve-Path "$PSScriptRoot\.."
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$ver4 = "$version.0"
$name = "FileLocksmithRS-$version-x64"
$dist = "$root\dist\$name"
$sdk = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory | Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } | Sort-Object Name -Descending | Select-Object -First 1
if (-not $sdk) { throw 'Windows SDK (makeappx/signtool) not found' }
$sdkbin = "$($sdk.FullName)\x64"

if (-not $SkipBuild) {
    Push-Location $root
    cargo build --release -p locksmith-cli -p locksmith-ui -p locksmith-shell -p locksmith-setup
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    Pop-Location
}

Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dist | Out-Null
foreach ($f in 'file-locksmith.exe','file-locksmith-ui.exe','locksmith_shell.dll','file-locksmith-setup.exe') {
    Copy-Item "$root\target\release\$f" $dist
}
Copy-Item "$root\LICENSE","$root\NOTICE.md" $dist

# --- signing certificate (created once) ---
$signDir = "$env:LOCALAPPDATA\FileLocksmithRS\signing"
New-Item -ItemType Directory $signDir -Force | Out-Null
$pfx = "$signDir\signing.pfx"; $cer = "$signDir\signing.cer"
$pw = ConvertTo-SecureString -String 'file-locksmith-rs' -Force -AsPlainText
if (-not (Test-Path $pfx)) {
    $cert = New-SelfSignedCertificate -Type Custom -Subject 'CN=File Locksmith RS' -KeyUsage DigitalSignature `
        -FriendlyName 'File Locksmith RS package signing' -CertStoreLocation 'Cert:\CurrentUser\My' `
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
& "$sdkbin\signtool.exe" sign /fd SHA256 /f $pfx /p 'file-locksmith-rs' "$dist\sparse.msix" | Out-Null
if ($LASTEXITCODE) { throw 'signtool failed' }

@"
File Locksmith RS $version

Install (per user, no administrator needed except one optional prompt):
    file-locksmith-setup.exe            (or: file-locksmith-setup.exe install [--add-to-path])
The one UAC prompt trusts the package certificate so the Windows 11 modern context menu can load.
Declining it keeps the classic menu ("Show more options" / Windows 10) fully working.

Uninstall: Settings > Apps, or  file-locksmith-setup.exe uninstall

Command line:  file-locksmith.exe --help
"@ | Set-Content "$dist\README.txt" -Encoding utf8

Compress-Archive -Path "$dist\*" -DestinationPath "$root\dist\$name.zip" -Force
Write-Host "Built $dist"
Get-ChildItem $dist | Select-Object Name, Length | Format-Table -AutoSize
