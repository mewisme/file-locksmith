# File Locksmith RS

An independent Rust reimplementation of the behavior of Microsoft PowerToys **File Locksmith**: find which processes
hold files, folders or drives open (or have a file loaded as a module), and end them. Not affiliated with Microsoft;
MIT licensed (see `LICENSE`, `NOTICE.md`). Baseline: PowerToys `ae2e7807a316c0b6227799013ff5d874e280431b`.

* `file-locksmith.exe <path>... [--json] [--kill] [--wait [--timeout ms]] [--help]` — CLI, output and exit codes compatible with `FileLocksmithCLI`.
* `file-locksmith-ui.exe` — the WinUI 3 window (started from the Explorer menu).
* Explorer menu entry "Unlock with File Locksmith RS": Windows 11 modern menu (sparse package) and classic menu.
* ~20x faster scans than the original (see `docs/PERFORMANCE.md`), and fixes several detection defects (`docs/AUDIT.md`).

## Install
Download the bundle (`dist/FileLocksmithRS-<ver>-x64.zip`, built below), unzip, run `file-locksmith-setup.exe` (per user).
One UAC prompt trusts the package certificate for the Windows 11 modern menu; declining keeps the classic menu.
`file-locksmith-setup.exe install --add-to-path` also puts the CLI on `PATH`. Uninstall: Settings > Apps or
`file-locksmith-setup.exe uninstall`. Other commands: `status`, `enable`, `disable`, `extended-menu on|off`.
Requires the Windows App Runtime 2.x (>= 2.6.4) for the UI (the same prerequisite as any WinUI 3 app; reactor uses the installed framework).

## Build
Requirements: Windows 10/11 x64, Rust (MSVC toolchain), Windows SDK (rc.exe, makeappx, signtool), Python 3 + Pillow only for icons/benchmarks.

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace --release
powershell -ExecutionPolicy Bypass -File packaging\build.ps1      # signed sparse MSIX + bundle + zip in dist\
```
`packaging/build.ps1` creates a self-signed signing certificate once in `%LOCALAPPDATA%\FileLocksmithRS\signing` (private key stays there; only
`signing.cer` ships). A release for other machines should be signed with a certificate you control and keep.

## Tests and tools
* `crates/locksmith-core` unit tests (path index, CLI, JSON, display), `locksmith-ipc` codec/transport, `locksmith-shell` in-process COM,
  `locksmith-setup` isolated-registry installer tests, `locksmith-fixture/tests` scanner + CLI end-to-end tests against fixture processes.
* `tests/visual/` screenshot harness (reference vs ours, light/dark), Explorer context-menu automation (`e2e_explorer.py`).
* `benchmarks/` reproducible suite (`run.py`, `ablation.py`, `ui_startup.py`, `report.py`). Docs: `docs/AUDIT.md` (source audit + parity matrix),
  `docs/ARCHITECTURE.md`, `docs/PERFORMANCE.md`, `docs/UI.md`, `docs/STATUS.md` (what is verified, what is not).
