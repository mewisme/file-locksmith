; FileLocksmithRS installer (Inno Setup 6.3+).
;
;   ISCC.exe /DVersion=0.1.3 /DArch=amd64 packaging\FileLocksmithRS.iss
;
; Normally invoked by packaging\build.ps1, which first assembles the bundle this script packs
; (executables, shell DLL, signed sparse MSIX and its public certificate).
;
; Silent install:   FileLocksmithRS_<ver>_windows_amd64_setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-
; Silent uninstall: "<install dir>\unins000.exe" /VERYSILENT /NORESTART
;
; The Explorer integration (classic COM handler, Windows 11 sparse package, certificate trust) is
; registered by FileLocksmithRSSetup.exe, which this script ships and calls; the uninstaller calls
; it again so nothing registered outlives the files.

#ifndef Version
  #define Version "0.1.3"
#endif
#ifndef Arch
  #define Arch "amd64"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\FileLocksmithRS-" + Version + "-x64"
#endif

#define AppName "FileLocksmithRS"
#define AppExe "FileLocksmithRS.exe"
#define CliExe "FileLocksmithRSCLI.exe"
#define SetupExe "FileLocksmithRSSetup.exe"
#define ShellDll "filelocksmithrs_shell.dll"
#define Repo "https://github.com/mewisme/file-locksmith"

[Setup]
; Never change AppId: upgrades and uninstall depend on it.
AppId={{291D0510-0590-4F72-BD06-D5C4754DD22C}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} {#Version}
AppPublisher=mewisme
AppPublisherURL={#Repo}
AppSupportURL={#Repo}/issues
AppUpdatesURL={#Repo}/releases
AppCopyright=MIT License. Not affiliated with Microsoft.
VersionInfoVersion={#Version}.0
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} setup
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
; x64 only: the shell extension must match Explorer's architecture and only x64 was built and tested.
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.19041
OutputDir=..\dist
OutputBaseFilename={#AppName}_{#Version}_windows_{#Arch}_setup
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
LicenseFile=..\LICENSE
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
ChangesEnvironment=yes
; Never let Setup use the Restart Manager: Explorer holds handles to FileLocksmithRS.exe (icons, shortcuts,
; context-menu launches) and the shell DLL, so Setup would list it as "using" the files and kill it, and with no
; restart the taskbar and desktop disappear. Our own running processes are stopped in [Code] instead.
CloseApplications=no
RestartApplications=no
UsedUserAreasWarning=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "shellext"; Description: "Add ""Unlock with {#AppName}"" to the Explorer context menu"; GroupDescription: "Explorer integration:"
Name: "addtopath"; Description: "Add {#CliExe} to PATH"; GroupDescription: "Command line:"
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#CliExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#SetupExe}"; DestDir: "{app}"; Flags: ignoreversion
; Explorer keeps the DLL loaded; [Code] renames a locked old copy out of the way before this runs.
Source: "{#SourceDir}\{#ShellDll}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\sparse.msix"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\signing.cer"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; Interactive installs: one optional UAC prompt: the package certificate must be trusted machine-wide for the Windows 11 menu.
; Declining keeps the classic menu working (setup prints which of the two registered).
Filename: "{app}\{#SetupExe}"; Parameters: "register --dir ""{app}"" --quiet"; StatusMsg: "Registering Explorer integration..."; Flags: runhidden waituntilterminated; Tasks: shellext; Check: not WizardSilent
; Silent installs never show a UAC prompt: the Windows 11 menu is registered only if the installer is already elevated
; (or the certificate is already trusted); otherwise only the classic menu is, and `register` can be run later.
Filename: "{app}\{#SetupExe}"; Parameters: "register --dir ""{app}"" --quiet --no-prompt"; Flags: runhidden waituntilterminated; Tasks: shellext; Check: WizardSilent

[UninstallRun]
Filename: "{app}\{#SetupExe}"; Parameters: "unregister --dir ""{app}"" --quiet"; RunOnceId: "UnregisterExplorerIntegration"; Flags: runhidden waituntilterminated; Check: not IsSilentUninstall
; A silent uninstall never shows a UAC prompt; the (public) package certificate stays trusted unless it runs elevated.
Filename: "{app}\{#SetupExe}"; Parameters: "unregister --dir ""{app}"" --quiet --no-prompt"; RunOnceId: "UnregisterExplorerIntegrationSilent"; Flags: runhidden waituntilterminated; Check: IsSilentUninstall

[UninstallDelete]
; Leftovers of shell DLLs that were locked during an upgrade, and the diagnostic log we created.
Type: files; Name: "{app}\*.old-*"
Type: filesandordirs; Name: "{localappdata}\{#AppName}\Logs"
Type: filesandordirs; Name: "{tmp}\{#AppName}"
Type: dirifempty; Name: "{localappdata}\{#AppName}"

[Code]
const
  UserEnvKey = 'Environment';
  SystemEnvKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function EnvRoot(): Integer;
begin
  if IsAdminInstallMode then Result := HKLM else Result := HKCU;
end;

function EnvKey(): String;
begin
  if IsAdminInstallMode then Result := SystemEnvKey else Result := UserEnvKey;
end;

function PathContains(const Path, Dir: String): Boolean;
begin
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Path) + ';') > 0;
end;

procedure AddToPath(const Dir: String);
var
  Path: String;
begin
  if not RegQueryStringValue(EnvRoot(), EnvKey(), 'Path', Path) then Path := '';
  if PathContains(Path, Dir) then Exit;
  if (Path <> '') and (Path[Length(Path)] <> ';') then Path := Path + ';';
  RegWriteExpandStringValue(EnvRoot(), EnvKey(), 'Path', Path + Dir);
end;

procedure RemoveFromPath(const Dir: String);
var
  Path: String;
  P: Integer;
begin
  if not RegQueryStringValue(EnvRoot(), EnvKey(), 'Path', Path) then Exit;
  Path := ';' + Path + ';';
  P := Pos(';' + Lowercase(Dir) + ';', Lowercase(Path));
  if P = 0 then Exit;
  Delete(Path, P, Length(Dir) + 1);
  if (Length(Path) > 0) and (Path[1] = ';') then Delete(Path, 1, 1);
  if (Length(Path) > 0) and (Path[Length(Path)] = ';') then Delete(Path, Length(Path), 1);
  RegWriteExpandStringValue(EnvRoot(), EnvKey(), 'Path', Path);
end;

procedure StopOwnProcesses();
var
  Rc: Integer;
begin
  // By exact image name, never Explorer. Failures (not running) are expected.
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, Rc);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#CliExe}', '', SW_HIDE, ewWaitUntilTerminated, Rc);
end;

procedure ParkLockedShellDll();
var
  Dll: String;
begin
  Dll := ExpandConstant('{app}\{#ShellDll}');
  if FileExists(Dll) and not DeleteFile(Dll) then
    // A DLL loaded by Explorer cannot be overwritten, but it can be renamed.
    RenameFile(Dll, Dll + '.old-' + GetDateTimeString('yyyymmddhhnnss', #0, #0));
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
  begin
    StopOwnProcesses();
    ParkLockedShellDll();
  end
  else if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToPath(ExpandConstant('{app}'));
end;

var
  SilentUninstall: Boolean;

// `UninstallSilent` may only be called while uninstalling, but Setup also evaluates [UninstallRun] checks while
// writing the uninstall information. Read it once in InitializeUninstall and let the checks use the copy.
function InitializeUninstall(): Boolean;
begin
  SilentUninstall := UninstallSilent;
  Result := True;
end;

function IsSilentUninstall(): Boolean;
begin
  Result := SilentUninstall;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
