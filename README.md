<div align="center">

<img src="assets/icon.png" alt="FileLocksmithRS logo" width="128" height="128">

# FileLocksmithRS

**Find out which processes are holding a file, folder or drive open - and end them.**
An independent, native Rust reimplementation of Microsoft PowerToys *File Locksmith*, with a WinUI 3 window, a command line and Windows Explorer integration.

[![CI](https://github.com/mewisme/file-locksmith/actions/workflows/ci.yml/badge.svg)](https://github.com/mewisme/file-locksmith/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mewisme/file-locksmith?include_prereleases)](https://github.com/mewisme/file-locksmith/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows 10/11 x64](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4)
![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange)

</div>

<p align="center">
  <img src="docs/images/ui-dark.png" alt="FileLocksmithRS window, dark theme" width="420">
  <img src="docs/images/ui-light.png" alt="FileLocksmithRS window, light theme" width="420">
</p>

<sub>Screenshots: the window with one expanded process card, on Windows 11. The user name is redacted.</sub>

> **Not affiliated with Microsoft.** FileLocksmithRS follows the behavior of PowerToys File Locksmith (reference commit
> [`ae2e780`](https://github.com/microsoft/PowerToys/tree/ae2e7807a316c0b6227799013ff5d874e280431b/src/modules/FileLocksmith)) and
> shares no code, package identity or CLSID with it. See [Credits](#credits) and [NOTICE.md](NOTICE.md).

## Features

- **Finds the locking processes** for files, several files, folders (recursively, at path boundaries) and drive roots: open file handles *and* loaded DLLs / running executables.
- **Explorer integration**: "Unlock with FileLocksmithRS" in the Windows 11 modern context menu (sparse MSIX package) and in the classic menu (COM handler).
- **WinUI 3 window** modeled on the original: expandable process cards, process ID, user, associated files, *Show files*, *End task*, reload, *Restart as administrator*, light/dark, Mica.
- **Command line** compatible with `FileLocksmithCLI`: `--json`, `--kill`, `--wait`, `--timeout`, same output and exit codes.
- **Fast**: about 21x faster than the original on a typical scan (36 ms vs 759 ms end to end), measured; details in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Careful**: End task only terminates the process you chose and refuses a reused PID; a stalled native query cannot freeze a scan; scans never kill anything.
- **Standalone**: no PowerToys, no service, no background process. Per-user install, clean uninstall.

## Install

Requirements: Windows 10 (2004) or Windows 11, **x64**. The window needs the Windows App Runtime 2.x (the usual WinUI 3 prerequisite).
Only Windows 11 build 26200 has been tested; see [docs/STATUS.md](docs/STATUS.md).

**One line (PowerShell):**

```powershell
irm https://get.mewis.me/file-locksmith.ps1 | iex
```

**Or download** `FileLocksmithRS_<version>_windows_amd64_setup.exe` from the [releases page](https://github.com/mewisme/file-locksmith/releases) and run it
(a portable `FileLocksmithRS_<version>_windows_amd64.zip` with `FileLocksmithRSSetup.exe` is published too).

The one-liner opens the **setup wizard** so you can review and click through the installation. It is per user by default (no administrator needed), adds the Start menu entry, puts `FileLocksmithRSCLI.exe` on `PATH` (a task you can untick) and registers the
Explorer menu.

In the wizard, enabling the Windows 11 menu asks for **one UAC approval** (Windows only loads a sparse package whose certificate is trusted machine-wide); declining keeps the classic menu.

For an unattended install set `FILELOCKSMITHRS_SILENT=1` (or run the setup exe with `/VERYSILENT`). A silent installer never shows UAC, so it registers only the classic menu unless it is already elevated; the one-liner then runs `FileLocksmithRSSetup register` once (one UAC prompt, skipped with `FILELOCKSMITHRS_NO_PROMPT=1`). To enable the modern entry later:
`& "$env:LOCALAPPDATA\Programs\FileLocksmithRS\FileLocksmithRSSetup.exe" register --dir "$env:LOCALAPPDATA\Programs\FileLocksmithRS"` (one prompt).
A silent uninstall likewise leaves the (public) package certificate trusted unless it runs elevated.

| Environment variable | Meaning |
| --- | --- |
| `FILELOCKSMITHRS_VERSION` | release tag to install (default: latest) |
| `FILELOCKSMITHRS_INSTALL_DIR` | install location (default `%LOCALAPPDATA%\Programs\FileLocksmithRS`) |
| `FILELOCKSMITHRS_ALL_USERS` | `1` for a machine-wide install (elevated shell) |
| `FILELOCKSMITHRS_SILENT` | `1` for an unattended install (no wizard); default is the interactive wizard |
| `FILELOCKSMITHRS_NO_PROMPT` | with `SILENT`: `1` to never show a UAC prompt (classic context menu only) |

Silent install of a downloaded installer: `FileLocksmithRS_<version>_windows_amd64_setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-`

## Uninstall

```powershell
$env:FILELOCKSMITHRS_UNINSTALL = '1'; irm https://get.mewis.me/file-locksmith.ps1 | iex
```

or *Settings > Apps > Installed apps > FileLocksmithRS*, or `"%LOCALAPPDATA%\Programs\FileLocksmithRS\unins000.exe" /VERYSILENT`.
It removes the program files, shortcuts, `PATH` entry, both Explorer registrations (classic handler, Windows 11 package), the certificate trust and the log folder.

## Usage

Right-click a file, folder or selection in Explorer and choose **Unlock with FileLocksmithRS** (Windows 11: in the modern menu; Windows 10 and *Show more options*: the classic menu).
The window lists every process using the selection. **End task** terminates that one process; **Reload** rescans; **Restart as administrator** reopens the same
selection elevated to see processes of other users.

### Command line

```text
FileLocksmithRSCLI [options] <path1> [path2] ...
  --kill      Kill processes locking the files
  --json      Output results in JSON format
  --wait      Wait for files to be unlocked
  --timeout   Timeout in milliseconds for --wait
  --help      Show this help message
  --about     Show the version, author and project link
  --open-repo Open the project page in the browser
```

```powershell
FileLocksmithRSCLI C:\data\report.xlsx              # PID <tab> user <tab> process
FileLocksmithRSCLI --json C:\data C:\logs\app.log   # {"processes":[{"pid":..,"name":..,"user":..,"files":[..]}]}
FileLocksmithRSCLI --wait --timeout 30000 C:\data\report.xlsx
FileLocksmithRSCLI --kill C:\data\report.xlsx
FileLocksmithRSCLI --about                          # version, author, project link
```

`--about` and `--open-repo` are additions (reserved words, they never scan). Output format, `--json` key order and exit codes follow the original (no arguments or no paths: exit 1; `--help`: exit 0; `--wait` timing out: exit 1).
`--wait` ignores `--kill` and `--json`, as the original does.

### Settings

Two per-user settings (the original keeps them in PowerToys Settings), changed with the setup tool in the install folder:

```powershell
FileLocksmithRSSetup enable | disable        # show / hide the context menu entry
FileLocksmithRSSetup extended-menu on|off    # only show the entry in the Shift (extended) menu
FileLocksmithRSSetup status
```

## Build from source

Requirements: Windows 10/11 x64, stable Rust with the MSVC toolchain, the Windows SDK (`rc.exe`, `makeappx`, `signtool`), and [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
cargo build --workspace --release          # target\release\FileLocksmithRS.exe, FileLocksmithRSCLI.exe, FileLocksmithRSSetup.exe, filelocksmithrs_shell.dll
powershell -ExecutionPolicy Bypass -File packaging\build.ps1   # signed sparse package, bundle, zip and setup.exe in dist\
```

Quality gates and release process: [docs/BUILDING.md](docs/BUILDING.md).

## Architecture

```text
locksmith-core      path index, result model, CLI state machine, JSON        (no Windows dependency)
locksmith-windows   handle table, name queries, modules, termination, elevation (the unsafe FFI boundary)
locksmith-ipc       Explorer -> window and UAC hand-off of the selected paths
locksmith-cli       FileLocksmithRSCLI.exe        locksmith-ui     FileLocksmithRS.exe (WinUI 3 via windows-reactor)
locksmith-shell     filelocksmithrs_shell.dll     locksmith-setup  FileLocksmithRSSetup.exe (registration helper)
```

The CLI and the window share one scanner. Details, the scan algorithm and the design decisions: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Benchmarks

Measured on one Windows 11 x64 machine against PowerToys 0.102.3101.0 (CLI wall time including process start, release builds):

| Scenario | PowerToys CLI p50 | FileLocksmithRS CLI p50 | Detected (ref / ours) |
| --- | --- | --- | --- |
| one file, one locking process | 758.8 ms | 35.7 ms | 1 / 1 |
| recursive directory | 759.5 ms | 35.9 ms | 1 / 1 |
| drive-wide | 781.8 ms | 44.1 ms | 148 / 148 |
| 40k extra open handles | 1127.1 ms | 182.7 ms | 2 / 2 |

Methodology, the ablation of each optimization, one optimization that was **rejected** because it caused false negatives, and the metrics that were *not* measured:
[docs/PERFORMANCE.md](docs/PERFORMANCE.md). Reproduce with `python benchmarks/run.py`.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| Menu entry missing on Windows 11 | Use *Show more options* (classic) or re-run the installer and accept the UAC prompt; see [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md). |
| Two "Unlock with ..." entries | PowerToys File Locksmith is installed as well; both can coexist. Disable one in PowerToys or with `FileLocksmithRSSetup disable`. |
| Window does not open | Install the Windows App Runtime 2.x; check `%LOCALAPPDATA%\FileLocksmithRS\Logs\ui.log`. |
| A process is not listed | Restart as administrator; protected processes cannot be inspected (same limitation as the original). |

## Documentation

[docs/README.md](docs/README.md) is the index: source audit and feature parity matrix, architecture, performance, UI notes, verification status (what is tested and what is not), building, troubleshooting.

## Changelog

See [CHANGELOG.md](CHANGELOG.md); each release's section is published as its GitHub release notes.

## Contributing

Issues and pull requests are welcome; read [CONTRIBUTING.md](CONTRIBUTING.md) first (gates, `unsafe` policy, Conventional Commits).

## License

[MIT](LICENSE). Third-party notice for the PowerToys-derived behavior: [NOTICE.md](NOTICE.md).

## Credits

- [Microsoft PowerToys](https://github.com/microsoft/PowerToys) File Locksmith (MIT) - the reference for behavior, strings and layout.
- [windows-rs](https://github.com/microsoft/windows-rs) (`windows`, `windows-sys`, `windows-reactor`) - Windows bindings and the WinUI 3 host.
- [Inno Setup](https://jrsoftware.org/isinfo.php) - the installer.
- Maintained by [@mewisme](https://github.com/mewisme).
