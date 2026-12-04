# Building, packaging and releasing

## Prerequisites

| Tool | Used for |
| --- | --- |
| Rust stable, MSVC toolchain (edition 2024) | everything |
| Windows SDK 10 (`rc.exe`, `makeappx.exe`, `signtool.exe`) | version resources, the sparse MSIX |
| [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) | the installer (`winget install JRSoftware.InnoSetup`) |
| Python 3 (+ Pillow for icons) | benchmarks, visual tests, `packaging/make-icons.py` |

## Quality gates

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

## Artifacts

| Cargo package | Binary |
| --- | --- |
| `locksmith-ui` | `FileLocksmithRS.exe` (the window) |
| `locksmith-cli` | `FileLocksmithRSCLI.exe` |
| `locksmith-setup` | `FileLocksmithRSSetup.exe` (registration helper / standalone installer) |
| `locksmith-shell` | `filelocksmithrs_shell.dll` (Explorer handlers) |

The names are set in each crate's `[[bin]]` / `[lib]` and repeated in `build.rs` (version resources), `packaging/` and the installer; keep them in sync.

## Packaging

```powershell
powershell -ExecutionPolicy Bypass -File packaging\build.ps1 [-SkipBuild] [-SkipInstaller]
```

The version is read from the workspace `Cargo.toml`. Output in `dist\` (git-ignored):

```text
FileLocksmithRS-<ver>-x64\                         bundle: executables, DLL, sparse.msix, signing.cer, LICENSE, NOTICE.md
FileLocksmithRS_<ver>_windows_amd64.zip            portable bundle (run FileLocksmithRSSetup.exe)
FileLocksmithRS_<ver>_windows_amd64_setup.exe      Inno Setup installer (packaging\FileLocksmithRS.iss)
```

* The sparse MSIX (`packaging/AppxManifest.xml`) is signed with a self-signed certificate (`CN=FileLocksmithRS`) generated once into
  `%LOCALAPPDATA%\FileLocksmithRS\signing` (the private key never leaves the build machine; only the public `signing.cer` ships).
  The package identity is `FileLocksmithRS.ContextMenu`; the publisher must equal the certificate subject.
* The installer's `AppId` in `FileLocksmithRS.iss` must never change (upgrades and uninstall depend on it); `install.ps1` repeats it.
* Installer behavior: per-user by default (`PrivilegesRequired=lowest`, `/ALLUSERS` opts in), x64 only, closes running `FileLocksmithRS.exe`
  (executables only, never Explorer), registers/unregisters the Explorer integration through `FileLocksmithRSSetup register|unregister`.

## Release (GitHub Actions)

Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml`: it runs the gates, `packaging\build.ps1`, and publishes the setup exe and the zip to the
release, with the exact names `install.ps1` downloads. Before tagging: bump `version` in the workspace `Cargo.toml` (the tag must match it) and move the `[Unreleased]` entries of `CHANGELOG.md` into a new `## [x.y.z]` section. The workflow publishes that section as the release notes (`packaging/release-notes.ps1`) and fails if it is missing or empty.
`.github/workflows/ci.yml` runs the gates on every push and pull request.

Releases are signed only with the throw-away self-signed package certificate; the installer exe itself is **not** Authenticode-signed, so Windows
SmartScreen may warn on first download.

## Tests and tools

* Unit and integration tests: `cargo test --workspace` (`crates/locksmith-fixture/tests` hold the scanner and CLI end-to-end tests).
* `tests/visual/`: screenshot harness against the installed PowerToys UI and Explorer context-menu automation (needs an interactive desktop).
* `benchmarks/`: `run.py`, `ablation.py`, `ui_startup.py`, `report.py`; results are anonymized by `scrub.py` (see [PERFORMANCE.md](PERFORMANCE.md)).
