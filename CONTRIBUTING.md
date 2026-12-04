# Contributing

Thanks for helping. FileLocksmithRS is a Windows-only Rust workspace; everything below runs on Windows 10/11 x64.

## Setup

Stable Rust (MSVC toolchain, edition 2024), the Windows SDK, and for installer work Inno Setup 6. See [docs/BUILDING.md](docs/BUILDING.md).
Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) before touching the scanner, the IPC or the shell extension.

## Gates (all must pass before a pull request)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

The integration tests start fixture processes that really hold files, directories and DLLs; they never touch unrelated processes.
If you change a scan or a CLI behavior, add a test to `crates/locksmith-fixture/tests`.

## Rules

- `unsafe` stays in the FFI boundaries (`locksmith-windows`, `locksmith-ipc`, `locksmith-shell`, `locksmith-setup`, the UI icon code) and every block has a `// SAFETY:` comment (enforced by clippy). No `unwrap`/`expect` on OS results in library code.
- Wrap handles in RAII types. Never terminate a thread; never kill a process during a scan.
- A performance change needs a before/after measurement from `benchmarks/` **and** proof that detection coverage did not drop (see the rejected object-address cache in [docs/PERFORMANCE.md](docs/PERFORMANCE.md)).
- Behavior parity is with the PowerToys baseline recorded in [docs/AUDIT.md](docs/AUDIT.md); deviations belong in the "different from the original" list of [docs/STATUS.md](docs/STATUS.md).
- Keep documentation, numbers and claims limited to what you ran. Do not put machine-specific paths, user names or machine names in code, tests, docs or benchmark results (`benchmarks/scrub.py` anonymizes results).
- `rustfmt.toml` sets the style; run `cargo fmt --all`.

## Commits and pull requests

[Conventional Commits](https://www.conventionalcommits.org/): `feat(scanner): ...`, `fix(ipc): ...`, `perf(paths): ...`, `test(core): ...`, `docs: ...`, `build(installer): ...`.
User-visible changes get a line under `[Unreleased]` in [CHANGELOG.md](CHANGELOG.md).
One logical change per commit, with its tests. Describe what you verified and what you could not (for example Windows 10).

## License

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE).
