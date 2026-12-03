# Source audit of PowerToys File Locksmith

Reference baseline: `microsoft/PowerToys` `main` at commit
**`ae2e7807a316c0b6227799013ff5d874e280431b`** (2026-12-03), `src/modules/FileLocksmith`.
The installed build used for runtime comparisons is PowerToys 0.102.3101.0 (`FileLocksmithCLI.exe`,
`PowerToys.FileLocksmithUI.exe`). Read-only reference; nothing from the source tree is copied
into this repository (only user-visible strings and measured geometry).

Files read in full: `FileLocksmithLibInterop/{FileLocksmith,NtdllExtensions,NtdllBase,NativeMethods}.cpp`,
`NtdllExtensions.h`, `FileLocksmithLib/{IPC.cpp,Constants.h}`, `FileLocksmithUI/ViewModels/MainViewModel.cs`,
`FileLocksmithXAML/{MainWindow.xaml,App.xaml.cs,Views/MainPage.xaml(.cs)}`, the four converters,
`Strings/en-us/Resources.resw`, `app.manifest`, `FileLocksmithCLI/{CLILogic.cpp,main.cpp,*.rc,tests}`,
`FileLocksmithExt/{ExplorerCommand.cpp,PowerToysModule.cpp,RuntimeRegistration.h}`,
`FileLocksmithContextMenu/{dllmain.cpp,AppxManifest.xml}`.

## What the original does

### Scanner (`find_processes_recursive`)
1. Each query path -> `CreateFileW(path, 0 access, share all, OPEN_EXISTING, BACKUP_SEMANTICS)` -> `NtQueryObject(ObjectNameInformation)`
   = kernel name (`\Device\HarddiskVolumeN\...`); non-openable paths are dropped silently. Directories (`GetFileAttributesW`) go to a
   dir map, everything else to a file map (`std::map`, last duplicate wins).
2. `NtQuerySystemInformation(SystemExtendedHandleInformation)` with a doubling buffer loop (64 KiB start).
3. **Every** handle of **every** process: `OpenProcess(PROCESS_DUP_HANDLE)` (cached per pid), `DuplicateHandle(DUPLICATE_SAME_ACCESS)`,
   `NtQueryObject(ObjectTypeInformation)`, keep only type `File`; then `GetFileType == DISK` and `NtQueryObject(ObjectNameInformation)` on a
   helper thread with a 200 ms stall timeout (the helper is abandoned when it stalls).
4. Match: exact file, exact dir, else linear scan over all dir names with a string prefix test `dir + "\"`; result path =
   original dir path + remainder. Comparison is **case-sensitive**.
5. Modules: for each process in the list (`SystemProcessInformation`, first entry skipped) `OpenProcess(QUERY_INFORMATION|VM_READ)`,
   `EnumProcessModules`, `GetModuleFileNameExW` per module, then **`CreateFileW` + `NtQueryObject` again per module** to get its kernel name.
6. Owner via `OpenProcessToken`/`LookupAccountSidW` for **every** process (not only matches), user name without domain.
7. Result per pid with files as a sorted unique `std::set<wstring>`; processes in system list order.

### UI
`MainWindow.xaml`: `WinUIEx.WindowEx` 680 wide, min 480x320, Mica, extended title bar with icon, title "File Locksmith" /
"Administrator: File Locksmith". `MainPage.xaml`: top row (bold text-only button with the path summary + tooltip, subtle Reload E72C,
subtle Restart-as-admin E7EF hidden when elevated), `ListView` of `SettingsExpander` cards (16x16 icon + name; warning glyph E7BA for
`SYSTEM`/`LOCALSYSTEM` + End task button F140 min-width 128; items Process ID / User / Files (N) + Show files), empty state (E9F3 32 px
+ "No results"), 48 px `ProgressRing`, two `ContentDialog`s (Close). `MainViewModel`: scan on `Loaded`, `IsLoading`, per-process exit watcher
(removes the row), End task = `Process.Kill()` (exit code -1; vanishes row if the process cannot be opened), Restart elevated = write
paths file + `ShellExecuteEx runas --elevated` + `Environment.Exit(0)`. `App.xaml.cs`: GPO check, `IsProcessElevated`, `SetDebugPrivilege`.

### CLI (`CLILogic.cpp`)
`--json --kill --wait --timeout <ms> --help`, anything else is a path. Behavior is reproduced exactly (see `locksmith-core::cli` tests):
no args -> usage, exit 1; `--help` -> exit 0 immediately; missing paths -> "Error: No paths specified." exit 1; `--timeout` parsed with
`std::stoi`; `--wait` ignores `--kill`, warns and ignores `--json`, polls every 200 ms, `elapsed > timeout` -> exit 1; `--kill`
terminates every found process with `TerminateProcess(h, 0)` then rescans and prints the *remaining* processes. Output is CRLF (`wcout`
text mode), JSON key order `pid,name,user,files` (verified against the installed binary).

### Explorer integration
* Classic: `FileLocksmithExt.dll` `IShellExtInit`+`IContextMenu` (`CLSID {84D68575-...}`), runtime-registered under
  `AllFileSystemObjects` and `Drive` handlers; hidden when disabled; honors "extended menu only".
* Windows 11: `FileLocksmithContextMenu.dll` `IExplorerCommand` (`CLSID {AAF1E27D-...}`) in a sparse MSIX
  (`Microsoft.PowerToys.FileLocksmithContextMenu`, `Directory` and `*`), hidden when disabled **or** when extended-only.
* IPC: `last-run.log` in `%LOCALAPPDATA%\Microsoft\PowerToys\File Locksmith\` (UTF-16LE, `\n` per path, empty line terminator), launched
  with `CreateProcess`/`RunNonElevatedEx`; elevation reuses the same file.
* Settings: `file-locksmith-settings.json` (`Enabled`, `showInExtendedContextMenu`) owned by the PowerToys Settings app.

## Defects and bottlenecks found (and what this project does about them)

| # | Finding in the original | Evidence | Here |
|---|---|---|---|
| 1 | `get_module_name` checks `GetLastError()==ERROR_INSUFFICIENT_BUFFER` without clearing it; `pid_to_user` deliberately leaves that error behind, so the **first module (the process's exe) of most processes is lost** | differential run: every process shows one extra file here (its own exe), e.g. `chrome.exe` | module names come from `GetMappedFileNameW`, no stale-error logic |
| 2 | `EnumProcessModules` from a 64-bit process lists only 64-bit modules of WOW64 processes | `windhawk.exe` 45 vs 11, `IDMan.exe` 109 vs 15 modules | `EnumProcessModulesEx(LIST_MODULES_ALL)` |
| 3 | per-module `CreateFileW` + `NtQueryObject` (~9,300 modules per scan) | 650 ms of a 776 ms scan | kernel name taken from the target's address space |
| 4 | every handle is duplicated and type-queried, 125k handles per scan | 56k type queries | calibrated `ObjectTypeIndex` filter, 5.7k duplications |
| 5 | owner looked up for **every** process (RPC to LSA) | -- | only for matching processes, cached per SID |
| 6 | `std::map` dir scan with string prefix per candidate | O(handles x dirs) | hash-per-prefix index, boundary aware |
| 7 | case-sensitive comparison | -- | case-insensitive (NTFS $UpCase approximation) |
| 8 | stalled helper threads abandoned without bound; each leaks a handle | `NtdllExtensions.cpp` comments | capped, deduplicated, self-cleaning (see ARCHITECTURE) |
| 9 | shared `last-run.log`: concurrent launches overwrite each other, readable by any local process | `IPC.cpp` | per-invocation mapping |
| 10 | handle/`HANDLE` leaks on early returns in `pid_to_user`, `process_modules` | code reading | RAII everywhere |
| 11 | `wcout` text mode loses non-ASCII output when redirected | -- | UTF-8 output, CRLF kept |
| 12 | End task acts on a pid (`Process.GetProcessById`) | `MainViewModel.cs` | pid + creation time verified on the same handle |
| 13 | `Environment.Exit(0)` right after `ShellExecuteEx` (file race) | `MainViewModel.cs` | parent waits for the elevated child to consume the request |

## Feature parity matrix

Legend: **T** tested automatically, **M** verified manually/visually on this machine (Windows 11 26200, x64), **-** not applicable.

| Original feature | Rust implementation | Verification |
|---|---|---|
| Kernel-name resolution of query paths (files, dirs, drive roots, long paths) | `locksmith-windows::kernel_name` | T `scan.rs` (long path, drive root, unicode) |
| Open file handles of all accessible processes | `handle_table` + `name_query` | T one/multi handle, two processes, multi files |
| Directory recursion at path boundaries | `locksmith-core::path_index` | T unit (boundary, nesting, roots) + integration |
| Loaded DLL / EXE modules | `modules` (`GetMappedFileNameW`) | T `loaded_dll_...`, `running_executable_...`, legacy-vs-new agreement |
| Name / PID / user / files per process, sorted unique | `scanner::assemble`, `core::model` | T metadata test |
| Process disappears mid-scan | PID+creation-time identity, tolerant opens | T exit + churn tests |
| 200 ms stalled-handle protection | worker abandonment (`name_query`) | T gated-stall test (injected), M natural stall not reproducible on this OS build |
| Elevation + SeDebugPrivilege | `elevation`, UI/CLI startup | M non-elevated only (see limitations) |
| CLI `--json --kill --wait --timeout --help`, exit codes, strings | `locksmith-core::cli`, `locksmith-cli` | T 21 CLI unit tests, M byte-compare with installed reference |
| JSON structure | `core::json` | T (captured reference sample) |
| UI window / Mica / title bar / min size / light+dark | `locksmith-ui` (windows-reactor) | M screenshots `tests/visual` |
| Path summary button + dialog | `core::display::describe_paths` | T unit, M visual |
| Reload / Restart as administrator | `app.rs`, `ipc::relaunch_elevated_with_paths` | T hand-off, M UAC path launch not exercised (UAC prompt disabled here) |
| Process cards, icons, warning glyph, Show files dialog, End task | `app.rs`, `icons.rs` | M visual diff 1.1% (dark) / 1.5% (light) of content pixels |
| Empty state, loading ring | `app.rs` | M visual diff 0.3% |
| End task terminates only that process | `process::terminate` | T identity logic by construction; M fixture kill via UI not automated |
| Process exit removes row | `process::wait_any_exit` | M |
| Windows 11 modern menu (files, folders, multi-select) | `locksmith-shell::modern` + sparse MSIX | T in-process COM, M real Explorer click |
| Windows 10 / "Show more options" classic menu | `locksmith-shell::classic` | T in-process, M real Explorer (classic menu active here) |
| Enabled / extended-only settings | HKCU `Software\FileLocksmithRS`, `setup enable/disable/extended-menu` | T |
| Concurrent invocations | per-invocation mapping | T 8 concurrent launches |
| Install / uninstall without PowerToys | `locksmith-setup` | T isolated-registry tests, M full install + uninstall (package, cert, keys, files) |
