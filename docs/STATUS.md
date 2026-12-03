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
* Installer: isolated-registry tests; full real install and uninstall cycles verified (package, certificate, registry, files, PATH untouched when not requested).
* UI: visual comparison (dark/light, collapsed/expanded/empty/dialogs); End task terminates only the chosen process and the row disappears;
  elevated restart preserves the paths and shows "Administrator: File Locksmith" without the restart button.

## Implemented, verified only partly
* Elevated scanning: verified with silent UAC (same counts as the reference when elevated). The UAC consent UI itself and "declined" path were not exercised.
* UI at 100% DPI only; keyboard/screen-reader behavior of expanders and dialogs not tested.
* Classic menu on Windows 11 verified in the menu this machine shows; the Windows 11 *modern* menu layout was not isolated (the machine uses the legacy menu).
* Package deployment requires a certificate trusted machine-wide (admin once). Not tested on a machine without developer mode other than via that mechanism.

## Missing or different from the original (deliberate)
* No PowerToys Settings integration or GPO check; the two settings live in `HKCU\Software\FileLocksmithRS` and are changed with `file-locksmith-setup`.
* CLI usage text names `file-locksmith.exe`; CLI/UI output is UTF-8 (the original loses non-ASCII when redirected).
* Context menu text is "Unlock with File Locksmith RS" and the app uses its own icon, CLSIDs, package identity and paths.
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
