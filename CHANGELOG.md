# Changelog

All notable changes are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the
project uses [Semantic Versioning](https://semver.org/). The section of a release is published as that GitHub release's notes
(`packaging/release-notes.ps1`, run by `.github/workflows/release.yml`), so every release **must** have a `## [x.y.z]` section here before its tag is pushed.

## [Unreleased]

## [0.1.3] - 2026-12-04
### Changed
- The PowerShell one-liner now opens the interactive setup wizard instead of installing silently. `FILELOCKSMITHRS_SILENT=1` restores the unattended install.
- **End task is refused for the Explorer process that runs the desktop and taskbar** (the owner of the shell window). A folder open in Explorer lists `explorer.exe` as a locker, and ending it killed the shell; Windows stops restarting a shell that is killed repeatedly, which leaves a black desktop and no taskbar. The button is disabled with a tooltip, and `--kill` reports it as not terminated. Other `explorer.exe` processes (folder windows) can still be ended. This deviates from PowerToys, which ends any process.

### Fixed
- The interactive installer failed at "Saving uninstall information" with `Cannot call "UninstallSilent" function during Setup`.

## [0.1.2]

### Added
- The window shows a footer with the version, the author (Mew) and a GitHub link that opens the project page.
- CLI: `--about` prints the version, author and project link; `--open-repo` opens the project page in the default browser.

## [0.1.1]

### Fixed
- The PowerShell one-liner now enables the Windows 11 context menu entry: after the silent install it runs `FileLocksmithRSSetup register` (one UAC prompt; `FILELOCKSMITHRS_NO_PROMPT=1` skips it). Previously the silent installer registered only the classic menu, so the entry was only under *Show more options*.

## [0.1.0]

First release. Behavior reference: PowerToys File Locksmith at commit `ae2e7807a316c0b6227799013ff5d874e280431b`.

### Added
- Native scanner: open handles and loaded modules for files, several files, folders (recursive, boundary-aware) and drive roots; process name, ID, user; long paths and Unicode.
- `FileLocksmithRSCLI.exe` compatible with `FileLocksmithCLI`: `--json`, `--kill`, `--wait`, `--timeout`, `--help`, same output and exit codes.
- `FileLocksmithRS.exe`: WinUI 3 window (Mica, light/dark, expandable process cards, Show files, End task, Reload, Restart as administrator), opened centered on the monitor the mouse is on.
- Explorer integration: Windows 11 modern menu (sparse MSIX package) and classic menu (COM handler); per-invocation hand-off of the selection without temp files.
- Inno Setup installer (per user, x64) with shortcuts, optional `PATH` entry and clean uninstall; silent installs and uninstalls never raise a UAC prompt. `install.ps1` one-liner for `get.mewis.me`.
- Benchmark suite with anonymized results, parity matrix, architecture, performance and status documentation.

### Performance
- About 21x faster than the PowerToys CLI on typical scans (36 ms vs 759 ms end to end), 6x with 40,000 extra handles; UI window visible in about 190 ms instead of about 300 ms. See `docs/PERFORMANCE.md`.

### Fixed (relative to the original)
- Each process's own executable is reported (the original loses it through a stale `GetLastError`), and 32-bit modules of 32-bit processes are found. See `docs/AUDIT.md`.

### Known limitations
- Verified only on Windows 11 x64 at 100% DPI; Windows 10, ARM64, other DPI scales and a real UAC consent prompt are untested. See `docs/STATUS.md`.

[Unreleased]: https://github.com/mewisme/file-locksmith/compare/v0.1.3...HEAD
[0.1.3]: https://github.com/mewisme/file-locksmith/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/mewisme/file-locksmith/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/mewisme/file-locksmith/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/mewisme/file-locksmith/releases/tag/v0.1.0
