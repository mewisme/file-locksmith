# Troubleshooting

## The Windows 11 menu entry is missing
* The modern entry needs the sparse package. Windows only deploys it when its signing certificate is trusted for the whole machine, which takes one
  UAC prompt during installation. If you declined it, the classic menu (*Show more options*, or the normal menu on Windows 10) still works.
  Re-run the interactive installer and accept the prompt. A raw silent installer (`/VERYSILENT`) never prompts, so it registers the modern entry only when already elevated (otherwise run `FileLocksmithRSSetup register --dir <install dir>` once); the interactive wizard (the one-liner default) does it for you, and `install.ps1` runs it after a silent install (`FILELOCKSMITHRS_SILENT=1`). Until the modern entry is registered, the item is only under *Show more options* on Windows 11. Check the state with `FileLocksmithRSSetup status` in the install folder (`modern menu : ...`).
* `FileLocksmithRSSetup status` also shows `enabled` and `extended only`. `FileLocksmithRSSetup enable` and `extended-menu off` restore the default.
* Explorer keeps shell extensions loaded. After an update, sign out or restart Explorer once to load the new DLL.

## Two "Unlock with ..." entries
PowerToys File Locksmith has its own entry ("Unlock with File Locksmith"). Both products can be installed; turn one off in PowerToys Settings or with `FileLocksmithRSSetup disable`.

## The taskbar or desktop went black
Ending the Explorer process that runs the desktop removes the taskbar and icons, and Windows stops restarting it after repeated kills. FileLocksmithRS never ends that process (the button is disabled), but other tools can. To get it back: press `Ctrl+Shift+Esc`, choose *Run new task*, and start `explorer.exe`.

## The window does not open
* The window is a WinUI 3 app and needs the Windows App Runtime 2.x.
* A short diagnostic log is written to `%LOCALAPPDATA%\FileLocksmithRS\Logs\ui.log` (size capped). It also records incomplete scans.

## A process I expect is not listed
* Handles of protected processes and, without elevation, of other users' processes cannot be inspected (the same limit as the original). Use *Restart as administrator*.
* Memory-mapped data files (not images/DLLs) are not reported, as in the original.
* A handle whose query hangs inside the kernel is skipped after 200 ms and the scan is flagged incomplete in the log.

## Uninstall leaves a `.dll`
Explorer may still have the shell DLL loaded. The uninstaller moves it to `%TEMP%` (`FileLocksmithRS-shell-*.dll`); it is released when Explorer unloads it and can be deleted afterwards.

## Installer details
Run the installer with `/LOG="%TEMP%\FileLocksmithRS-setup.log"` to get a log. Exit code 0 is success.
