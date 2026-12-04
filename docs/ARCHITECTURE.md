# Architecture

```text
locksmith-core      platform independent: PathIndex, result model, CLI state machine, JSON, display helpers, strings
locksmith-windows   unsafe FFI boundary: handle table, name queries, modules, process list, termination, elevation
locksmith-ipc       codec + Windows transport (inherited / named mapping), strict validation
locksmith-cli       FileLocksmithRSCLI.exe      (core::cli + windows scanner)
locksmith-ui        FileLocksmithRS.exe         (WinUI 3 via windows-reactor)
locksmith-shell     filelocksmithrs_shell.dll   (IExplorerCommand + IContextMenu)
locksmith-setup     FileLocksmithRSSetup.exe    (registration helper called by the Inno Setup installer; also a standalone per-user installer)
locksmith-build     build.rs helper (icon, version info, manifest)
locksmith-fixture   dev: lock-holding processes; hosts the scanner/CLI integration tests
locksmith-bench     dev: scan benchmark harness
```

The CLI, the GUI and the benchmark harness use the same `locksmith_windows::Scanner`; there is no second detection algorithm.

## Scanner (`locksmith-windows`)

1. **Query paths** -> kernel names (`CreateFileW(0 access, share all, BACKUP_SEMANTICS)` + `NtQueryObject`), inserted into
   `core::PathIndex` (hash per path-component prefix, case-insensitive, boundary-aware, exact beats prefix, shallow beats deep,
   drive roots match only below). Long paths get `\\?\`.
2. **Process list** (`NtQuerySystemInformation(SystemProcessInformation)`) *before* the handle table: it provides names and creation
   times so a PID reused in between is detected (`GetProcessTimes` on the opened handle).
3. **Handle table** (`SystemExtendedHandleInformation`): the buffer is sized from `ReturnLength` (+25%) instead of doubling.
   `ObjectTypeIndex` of `File` is **learned at run time** from a handle the scan opens itself and finds in the table, never hard-coded;
   if calibration fails the filter is disabled (every handle becomes a candidate and the kernel is asked for its type, as in the original).
   Candidates are sorted by pid and the multi-megabyte table is dropped immediately.
4. **Name resolution** (`name_query`): a bounded pool (`clamp(cores,2,8)`) of worker threads takes per-process chunks. For each
   handle: `DuplicateHandle` -> `GetFileType == DISK` -> `NtQueryObject(name)` -> `PathIndex::lookup` on the raw UTF-16 buffer
   (no allocation for non-matches; only matches become `String`s).
   * **Stall isolation.** These calls can block forever on some handles. Each worker publishes a progress counter; the coordinator
     (caller thread) abandons a worker with no progress for `stall_timeout` (200 ms like the original): its remaining range is
     re-queued, a replacement worker starts, the stuck handle is recorded (`ScanStatus::stalled_handles`) and in a process-wide
     table so later scans skip it instead of burning another thread. An abandoned worker owns only `Arc`-shared state and its own
     duplicated handle; if it ever wakes it closes the handle, unregisters itself and exits. At most 16 workers can be stuck
     simultaneously; beyond that the remainder is reported as incomplete rather than hanging. No thread is ever terminated.
     An isolated worker *process* was considered and rejected: it would add a process spawn (~ms) to every scan to bound a failure
     that this design already bounds in memory and threads.
5. **Modules** (`modules`): bounded parallel `EnumProcessModulesEx(LIST_MODULES_ALL)` + `GetMappedFileNameW` per module, matched
   directly as kernel names.
6. **Assembly**: hits sorted by (pid, UTF-16 order) and de-duplicated; processes in system order; owner resolved only for processes
   that matched, cached per SID.

`ScanReport` carries `ScanStatus` (failure, stalled handles, inaccessible processes/handles, unresolved paths, module failures) so
callers can tell "nothing locks this" from "could not fully look"; the UI/CLI keep the original presentation (the UI logs incomplete scans).

## Safety
`unsafe` is confined to `locksmith-windows`, `locksmith-ipc::transport`, `locksmith-shell`, `locksmith-setup` (registry, certs), the
UI's icon extraction and the fixtures; every block has a `SAFETY:` comment (clippy `undocumented_unsafe_blocks` is enforced).
Handles are `OwnedHandle`; there are no `unwrap`/`expect` on OS results in library code.

## Process termination
`process::terminate(pid, start_time, exit_code)` opens the process once, compares the creation time on that handle with the one the
scan reported, and only then calls `TerminateProcess` on it. Mismatch or already exited -> `Gone`; scans never terminate anything.
GUI: End task uses exit code -1 (like .NET `Process.Kill`), CLI `--kill` uses 0 (like the original CLI).

## IPC (`locksmith-ipc`)
Original: shared `last-run.log`. Here, per invocation and in memory:
* Explorer -> UI: an anonymous *inheritable* file mapping holds the request; the UI is started with `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`
  limiting inheritance to that handle. No name, no file, no thread in Explorer, unreachable by other processes.
* UI -> elevated UI: UAC creates an unrelated process, so a *named* mapping (random 128-bit name, DACL = current user only,
  `ERROR_ALREADY_EXISTS` rejected) is used; the elevated process reads it, sets a consumed flag, and the original process stays alive until it
  sees the flag (or the child exits / 30 s), then exits. UAC cancel leaves the window as is.
* Wire format: `FLSK`, version, count, length-prefixed UTF-16; limits 100k paths, 32,768 units/path, 16 MiB; embedded NULs, trailing bytes,
  lying counts and invalid UTF-16 rejected (unit + fuzz-style tests). A request can only name paths to query.

## Explorer integration
* `filelocksmithrs_shell.dll` has two COM classes with own CLSIDs (`{5EEF415D-...}` modern, `{9A41E270-...}` classic); `DllCanUnloadNow` counts live objects;
  COM interface pointers are held as `AgileReference`.
* Modern menu: sparse MSIX `FileLocksmithRS.ContextMenu` (`Directory` and `*`). The package declares a dependency on the Windows App
  Runtime framework because **processes started from Explorer inherit the package identity** and an identity-bearing process cannot use the
  unpackaged bootstrap (found the hard way: "Class not registered 0x80040154"; fixed with the manifest dependency).
* Classic menu: `HKCU\Software\Classes\{AllFileSystemObjects,Drive}\ShellEx\ContextMenuHandlers\FileLocksmithRS`.
* Settings (`HKCU\Software\FileLocksmithRS`: `Enabled`, `ShowInExtendedContextMenu`) change behavior immediately (read on every call):
  disabled hides both handlers; extended-only hides the modern entry and shows the classic one only with Shift.
* Installer: an Inno Setup script (`packaging/FileLocksmithRS.iss`) copies the files, creates the shortcuts and the optional `PATH`
  entry, then runs `FileLocksmithRSSetup.exe register --dir <app>`, which registers the classic handler, trusts the package
  certificate in `LocalMachine\TrustedPeople` through one short elevated helper (Windows refuses to deploy a package whose signer is not
  trusted machine-wide; verified) and registers the package through `PackageManager`. The uninstaller runs `unregister --dir <app>`
  first (package, certificate, keys, settings), then Inno deletes the files. A shell DLL that Explorer still has loaded is renamed aside
  during an upgrade (`*.old-*`) and moved to `%TEMP%` during uninstall. Each release carries a freshly generated self-signed
  certificate named `CN=FileLocksmithRS`; trusting a new one removes the stale same-name trust left by an earlier release.
  `FileLocksmithRSSetup.exe install|uninstall` (no Inno) remains available for the portable zip.

## UI framework decision
`windows-reactor` 0.101 (real WinUI 3, Mica, Expander, ContentDialog, ProgressRing) was spiked first and reproduces the layout with small
workarounds (see `docs/UI.md`); Slint was therefore not needed.
