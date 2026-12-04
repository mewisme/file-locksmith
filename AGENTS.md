# Repository Guidelines

## Project Overview
FileLocksmithRS: a Windows-only (x64) Rust reimplementation of Microsoft PowerToys *File Locksmith*. It finds which processes hold files, folders or drives open (handles and loaded modules) and can end them. It ships as a WinUI 3 window, a CLI, Explorer context-menu handlers and an Inno Setup installer. Behavior reference: PowerToys commit `ae2e7807a316c0b6227799013ff5d874e280431b` (see `docs/AUDIT.md`). MIT; not affiliated with Microsoft.

## Architecture & Data Flow
Cargo workspace (`crates/*`, edition 2024, resolver 3). `unsafe` lives only in FFI boundaries.

| Crate | Output | Role |
| --- | --- | --- |
| `locksmith-core` | lib | No OS calls: `PathIndex`, `ProcessResult`/`ScanReport`/`ScanStatus`, CLI state machine (`cli::run_command` over `ProcessFinder`/`ProcessTerminator`/`Clock` traits), JSON, display helpers, **all user-visible strings** (`strings.rs`) |
| `locksmith-windows` | lib (`cfg(windows)`, 64-bit only) | The scanner and process/elevation primitives |
| `locksmith-ipc` | lib + probe | Hand-off of selected paths Explorer -> UI -> elevated UI |
| `locksmith-cli` | `FileLocksmithRSCLI.exe` | Thin wrapper over core CLI + scanner |
| `locksmith-ui` | `FileLocksmithRS.exe` | WinUI 3 window via `windows-reactor` |
| `locksmith-shell` | `filelocksmithrs_shell.dll` (cdylib+rlib) | COM: modern `IExplorerCommand` + classic `IShellExtInit`/`IContextMenu` |
| `locksmith-setup` | `FileLocksmithRSSetup.exe` | Registration helper called by Inno (`register`/`unregister`) and a standalone installer |
| `locksmith-build` | build helper | `embed()` writes VERSIONINFO/icon/manifest from `build.rs` |
| `locksmith-fixture`, `locksmith-bench` | dev only | Lock-holding fixture processes + integration tests; benchmark harness |

**Scan flow** (`Scanner::scan` in `crates/locksmith-windows/src/scanner.rs`): query paths -> kernel names -> `PathIndex` -> `process_list` (before the handle table, to detect PID reuse) -> `handle_table` -> `name_query` (worker threads) -> `modules` -> sort/dedup. CLI, UI and `locksmith-bench` share this one scanner; never add a second detection path.

**Launch flow**: Explorer -> `locksmith-shell` (`launch.rs`, fresh thread, never runs UI in-process) -> anonymous inheritable file mapping (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`) -> `FileLocksmithRS.exe`. UAC restart uses a named mapping (random name, current-user DACL, consumed flag, 30 s).

## Key Directories
- `crates/` all code; `crates/locksmith-fixture/tests/` scanner + CLI end-to-end tests
- `packaging/` `AppxManifest.xml` (sparse MSIX), `app.manifest`, `FileLocksmithRS.iss`, `build.ps1`, `release-notes.ps1`, `make-icons.py`, `assets/` (generated, committed)
- `benchmarks/` `run.py`, `ablation.py`, `ui_startup.py`, `report.py`, `scrub.py`, `results/`
- `tests/visual/` interactive screenshot/Explorer automation (Python, needs a desktop)
- `docs/` audit + parity matrix, architecture, performance, UI, status, building, troubleshooting; `.github/workflows/` CI + release; `install.ps1` one-liner installer

## Development Commands
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace --release
cargo test -p locksmith-fixture --test scan stall        # one binary / name filter
powershell -ExecutionPolicy Bypass -File packaging\build.ps1 [-SkipBuild] [-SkipInstaller]   # dist\: bundle, zip, setup.exe
python benchmarks/run.py --out benchmarks/results/<name>.json
```
Needs the Windows SDK (`makeappx`, `signtool`), Inno Setup 6 (`ISCC.exe`), Python + Pillow (icons/benchmarks only).

## Code Conventions & Common Patterns
- Format: `rustfmt.toml` (`max_width=120`, `use_small_heuristics="Max"`). Run `cargo fmt --all`.
- **Unsafe**: each block has a `// SAFETY:` comment (clippy `undocumented_unsafe_blocks` + `-D warnings`). No `unwrap`/`expect` on OS results in library code (build scripts may `expect`). Handles are RAII (`OwnedHandle`).
- **Errors**: Win32/NTSTATUS paths return `Result<_, u32>`/`NTSTATUS` printed as `{e:#010x}`; core/IPC use typed enums; `main` maps to exit codes (setup: usage 1, error 2). Recover poisoned mutexes with `unwrap_or_else(|e| e.into_inner())`.
- **Threads, no async runtime**: scanner worker pool with stall abandonment (`MAX_STUCK=16`, never terminate a thread); shell objects hold `AgileReference` and count `LIVE_OBJECTS`.
- **UI state**: `windows-reactor` component in `locksmith-ui/src/app.rs`: `Msg` enum -> `update`/`view`; background work via `spawn_background` with cancel token; rows keyed by an atomic key; exit events generation-checked; launch data in a `OnceLock`.
- **Testability by traits**: OS access in the CLI sits behind `ProcessFinder`/`ProcessTerminator`/`Clock`.
- Strings: add user-visible text only in `locksmith-core/src/strings.rs` (`\n`; the CLI converts to CRLF). Window title stays "File Locksmith" (parity).
- Naming: crates `locksmith-*`; product/exe names `FileLocksmithRS*`; registry `HKCU\Software\FileLocksmithRS` (`Enabled`, `ShowInExtendedContextMenu`).
- Do not break these decisions: File type index is **calibrated at run time** (never hard-code); **no object-address cache** (non-elevated callers get `Object=0` -> false negatives); terminate only with `(pid, start_time)` identity; scans never kill anything.

## Important Files
- Entry points: `crates/locksmith-cli/src/main.rs`, `crates/locksmith-ui/src/main.rs` (+ `app.rs`), `crates/locksmith-setup/src/main.rs`, `crates/locksmith-shell/src/lib.rs`
- `crates/locksmith-windows/src/{scanner,name_query,handle_table,modules,process}.rs`; `crates/locksmith-core/src/{path_index,cli,strings}`
- **Names that must stay in sync** (rename = edit all): Cargo `[[bin]]`/`[lib]` names and each crate's `build.rs`; `packaging/build.ps1` copy list; `FileLocksmithRS.iss` `#define`s; `AppxManifest.xml` (`Executable`, DLL `Path`, CLSID `5EEF415D-6341-4F3A-B706-06DF85CE48AF`, verb id, identity `FileLocksmithRS.ContextMenu`, publisher `CN=FileLocksmithRS` = certificate subject); `crates/locksmith-setup/src/package.rs` `FAMILY` (hash derives from the publisher); Inno `AppId` `{291D0510-0590-4F72-BD06-D5C4754DD22C}` (**never change**; repeated in `install.ps1`); repo URL in Cargo, `.iss`, `install.ps1`.
- Version: first `version =` in root `Cargo.toml` feeds the MSIX, Inno, the release tag check and the `## [x.y.z]` section of `CHANGELOG.md`.
- The manifest registers `FileLocksmithRSCLI.exe` as the Application on purpose (Explorer-launched processes inherit package identity, so it declares a `PackageDependency` on Windows App Runtime 2.x). `locksmith-build` assumes crates sit exactly at `crates/<name>`.
- Installer (`FileLocksmithRS.iss`): per-user, x64, `register`/`unregister` via `FileLocksmithRSSetup`; silent mode passes `--no-prompt` (never raises UAC; the modern menu is registered only when already elevated).

## Runtime/Tooling Preferences
Windows 10/11 x64 only; stable Rust, MSVC toolchain. Cargo is the only package manager; no Node/Bun. Installer is Inno Setup (`ISCC.exe`). Package signing uses a self-signed cert in `%LOCALAPPDATA%\FileLocksmithRS\signing` (local builds reuse it; CI generates a new one per run; never commit `*.pfx`). On this dev machine PowerShell PKI cmdlets need `$env:PSModulePath` reset to the system modules; `taskkill` needs a single slash.

## Testing & QA
- ~100 tests: core unit (42), IPC (5+6), shell COM (2), setup (3), fixture integration `scan.rs` (22) and `cli.rs` (8, runs the real CLI exe).
- Fixture: `locksmith-fixture <cmd>` (`hold`, `hold-many`, `hold-excl`, `load-dll`, `pipe`; prints `READY <pid>`, exits on stdin EOF). Helpers in `tests/common/mod.rs`: `Fixture::hold`, `temp_dir`, and `stall_lock()` -- take it in any test asserting a *complete* scan, since the stall test leaves a process-wide stuck handle.
- A scan or CLI behavior change needs a test in `crates/locksmith-fixture/tests`. Performance changes need a before/after from `benchmarks/` **and** proof that coverage did not drop.
- Risks: `com.rs` writes real HKCU values; `repeated_scans_do_not_leak_handles` is sensitive to parallel handle churn; `tests/visual/e2e_explorer.py` runs `taskkill /IM explorer.exe` (can kill the whole shell -- avoid).
- Docs must only claim what was run: update `docs/STATUS.md` (verified vs not) and `docs/PERFORMANCE.md` with code. No machine-specific paths, user names or machine names anywhere; `benchmarks/scrub.py` anonymizes results.
- Commits: Conventional Commits; in this environment commit only through the eval `commit` namespace (never `git add`/`git commit`). User-visible changes get a line under `[Unreleased]` in `CHANGELOG.md`; a release needs its `## [x.y.z]` section before the tag (the workflow publishes it as the notes and fails otherwise).
