# Status report (what is verified, what is not)

Environment of all verification: one Windows 11 (build 26200) x64 machine, UAC prompts disabled (elevation succeeds silently),
developer mode on, per-user PowerToys 0.102.3101.0 installed as the reference. **Windows 10 was not available.**

## Implemented and tested
* Scanner: files, multiple files, directories (recursive at path boundaries), drive roots, long paths, Unicode/emoji, case-insensitive queries,
  handles + loaded DLL + running EXE modules, many handles, multiple processes/files, exiting and churning processes, concurrent scans,
  no handle leaks, stalled-query isolation (injected), PID-reuse-safe termination — `crates/locksmith-fixture/tests/scan.rs` (22 tests).
* Differential check against the installed reference CLI on 10 benchmark scenarios plus elevated drive-wide: same detections (the only
  differences are transient processes and the *additional* correct results listed in `docs/AUDIT.md`).
* CLI parity (usage, exit codes, `--json` structure and key order, CRLF, wait/timeout/kill semantics, UTF-8 paths): 21 unit tests + 8 end-to-end tests,
  byte comparison with the reference binary.
* IPC codec and transport (inherited and named hand-off, 8 concurrent launches, malformed input).
* Explorer handlers: in-process COM tests of both classes (title, icon, state, multi-selection, Unicode, enable/extended-only, unloadability) and
  real-Explorer end-to-end (menu entry present, click launches the UI with the selection) on the installed build.
* Installer: isolated-registry tests (3); real silent runs of the Inno Setup installer on this machine: install, upgrade over an existing install,
  then `unins000.exe /VERYSILENT` left no files, package, certificate trust, Uninstall entry, `PATH` entry, shortcut, registry key or log behind.
  After the install, real Explorer showed the entry (modern and classic menu invocation) and a click started the UI with the selected file.
* UI: visual comparison (dark/light, collapsed/expanded/empty/dialogs); End task terminates only the chosen process and the row disappears;
  elevated restart preserves the paths and shows "Administrator: File Locksmith" without the restart button.

## Implemented, verified only partly
* Elevated scanning: verified with silent UAC (same counts as the reference when elevated). The UAC consent UI itself and "declined" path were not exercised.
* UI at 100% DPI only; keyboard/screen-reader behavior of expanders and dialogs not tested.
* Classic menu on Windows 11 verified in the menu this machine shows; the Windows 11 *modern* menu layout was not isolated (the machine uses the legacy menu).
* Silent mode (`/VERYSILENT`) passes `--no-prompt`: no UAC prompt is ever raised, so the Windows 11 menu needs an elevated installer or an earlier trust. The not-elevated silent path could not be exercised here (UAC is disabled, the session is always elevated).
* Installer: only the per-user (`/CURRENTUSER`) mode was run. `/ALLUSERS` (machine-wide, HKLM `PATH`) was not; the Explorer registration it performs is still per user.
  `install.ps1` was parse-checked and its uninstall branch run locally; its download/install branch and the release workflow need a published release to be exercised.
  The GitHub Actions workflows (`.github/workflows`) have not been run.
* Package deployment requires a certificate trusted machine-wide (admin once). Not tested on a machine without developer mode other than via that mechanism.

## Missing or different from the original (deliberate)
* No PowerToys Settings integration or GPO check; the two settings live in `HKCU\Software\FileLocksmithRS` and are changed with `FileLocksmithRSSetup enable|disable|extended-menu`.
* The shell Explorer cannot be ended: `process::terminate` returns `TerminateError::Shell` for the owner of `GetShellWindow()`, the UI disables its End task button and `--kill` reports it as failed. A real folder opened in Explorer listed both the shell and a folder-host `explorer.exe`; ending them through `--kill` made the taskbar vanish and Windows restarted the shell (new PID within 0.2 s). The black desktop itself was not reproduced; the repeated-kill restart limit is Windows behaviour, not measured here. After the change `--kill` left the shell running (same PID) and the UI showed the button disabled.
* CLI additions: `--about` and `--open-repo`, listed in the usage text (so the usage text is no longer byte-identical to the original's apart from the program name). The window has a footer with version, author and a GitHub link. `--open-repo` and the footer click were run on this machine (a browser opened the repository page; the click could not be separated from the CLI call in that check).
* CLI usage text names `FileLocksmithRSCLI.exe` (the original names `FileLocksmithCLI.exe`); CLI/UI output is UTF-8 (the original loses non-ASCII when redirected).
* Context menu text is "Unlock with FileLocksmithRS" and the app uses its own icon, CLSIDs, package identity and paths.
* x64 only (the NT structure layouts are 64-bit; ARM64 untested).
* The classic menu has no dedicated "Show more options" de-duplication beyond what Windows does.

## Confirmed performance improvements / non-improvements
See `docs/PERFORMANCE.md`: ~21x end-to-end CLI (759 -> 36 ms typical), 6x with 40k extra handles, CPU 650 -> ~100 ms per scan, UI start 299 -> 190 ms,
idle UI memory 142 -> 98 MB. The object-address cache was faster but produced a false negative and was removed. Thread counts above 4 trade CPU for latency.

## Known limitations
* Handles of protected/PPL processes and (without elevation) other users' processes cannot be duplicated; reported in `ScanStatus` and invisible in the UI as in the original.
* A handle whose query stalls is skipped (flagged incomplete); at most 16 workers may be stuck at once.
* Updating while Explorer has the shell DLL loaded renames the old DLL aside (`*.old-*`); it is deleted on the next install/uninstall or after Explorer restarts.
* Memory-mapped (non-image) files are not reported, as in the original.
