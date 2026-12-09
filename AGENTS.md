# Repository Guidelines

## Project Structure

- `src/` contains the Rust background process, agent CLI, device discovery, settings, and updates. Device integrations live in `src/adapters/`.
- `ui/` contains the C++/WinRT and WinUI 3 frontend. UI changes should use the existing Rust-to-UI IPC.
- `assets/` holds icons, `locales/` holds English and Simplified Chinese strings, and `vendor/` holds third-party code and license notices.
- `scripts/` and `build_support/` handle builds, checks, packaging, and resource generation. `target/`, `dist/`, and `app/` are local output or trial directories.
- `docs/` holds maintained user and developer documentation; start at `docs/README.md`. `docs/UNSUPPORTED-DEVICES.md` is the copy-paste Agent runbook for unsupported devices.
- `AGENTS.md` is the canonical agent instruction file. `CLAUDE.md` is a symlink to it; edit `AGENTS.md` and keep the symlink intact.

## Build and Run

Use Windows 11 24H2 or newer (x64), PowerShell 7, the Rust toolchain pinned in `rust-toolchain.toml`, and Visual Studio 2026 with the v145 C++ desktop toolset and Windows SDK 26100.

- `pwsh -NoProfile -File scripts/dev/check.ps1` runs workflow regression checks, locale parity, Rust formatting, Clippy, Rust tests (including the path-aware Rust/WinUI JSON contract), C++ formatting, and dependency policy. Pass `-Staged` for the commit hook; it selects affected groups, checks the JSON contract for C++ changes, checks all C++ files for formatter configuration changes, and uses cargo-deny's offline mode. Full checks refresh advisories online. Pass `-Full` before pushing; CI always uses the full pass.
- `pwsh -NoProfile -File scripts/build/build.ps1` runs those checks, builds the release backend and WinUI frontend, then runs clang-tidy only when `ui/` or lint configuration changed. A local build analyzes only changed root `ui/*.cpp` files; header, XAML, project, lint, compile-database, or deletion changes force a full clang-tidy pass. CI and `-Full` always run the full pass. Pass `-SkipTidy` for a build without clang-tidy.
- `pwsh -NoProfile -File scripts/dev/fix.ps1` regenerates resources and applies `cargo fmt` plus `clang-format`. With `-Staged`, it only formats staged C++ files and never rewrites unrelated Rust files.
- `pwsh -NoProfile -File scripts/dev/install-hooks.ps1` calls the native Lefthook installer. If `core.hooksPath` is already configured, installation fails without replacing the existing manager; integrate `lefthook run pre-commit` and `lefthook run pre-push` there or run checks manually. Hooks are convenience only; CI is the source of truth.
- `./target/release/powerdock.exe --preview` opens the UI with simulated data. Keep the sibling `ui/` directory alongside the executable.

## Coding Style

[STYLE.md](STYLE.md) is the normative guide, based on Google C++ Style Guide, C++ Core Guidelines, Microsoft C++ Core Guidelines checkers, WinUI 3 guidance, Rust Style Guide, and Rust API Guidelines. In short: four spaces by default and two for YAML, XAML, `.vcxproj`, and `.props` files. Use `cargo fmt` for Rust and `.clang-format` for C++; never hand-align. Rust uses `snake_case`; C++ deliberately keeps the repository's WinUI naming (PascalCase functions, camelCase members).

Lints are part of the build contract: the `[lints]` table and `clippy.toml` for Rust, `.clang-tidy` for C++, and `deny.toml` for dependency policy. Every `unsafe` block needs an adjacent `// SAFETY:` line stating its invariant; every `unsafe fn`, including private functions, needs a `# Safety` caller contract. Keep native operations narrowly scoped and prefer safe bindings; the battery model and protocol table forbid unsafe code. `NOLINT` must use `NOLINT(rule): reason` or `NOLINTNEXTLINE(rule): reason`; `#[allow]` must be narrow and carry a written reason.

Keep translation keys and placeholder names aligned across both locale JSON files. Generate `.resw` files with `scripts/build/generate-resources.ps1`.

## Testing

Use Rust’s built-in `#[test]` framework. Put regression tests alongside the owning module, following its `tests.rs` or inline `#[cfg(test)]` pattern. Use descriptive names and run `cargo test --locked` or `cargo test --locked <filter>`. The host/frontend JSON contract is enforced by `src/ui/tests/contract.rs`; it checks nested paths and value types, so renaming a field or moving it under another object without updating `ui/*.cpp` fails that test. For protocol changes, test on real hardware and follow [CONTRIBUTING-DEVICES.md](CONTRIBUTING-DEVICES.md).

Follow [REVIEW.md](REVIEW.md) for semantic, lifetime, concurrency and failure-path review. [PERFORMANCE.md](PERFORMANCE.md) defines repeatable resource and benchmark scenarios. `scripts/performance/test-performance.ps1` reuses a Release build for idle preview budgets and Hyperfine CLI measurements; `scripts/performance/profile-ui.ps1` records repeated WinUI navigation with WinApp CLI. Keep performance sampling out of commit hooks; CI selects backend performance checks by changed paths. Synthetic results do not replace real-device background measurements.

## Commits and Pull Requests

Follow the existing `feat: initial PowerDock public preview` example with a short, descriptive subject. Use the [PR template](.github/pull_request_template.md) to explain the problem, behavior change, and checks run. For build or packaging changes, verify the full package. For device protocol or Windows interaction changes, report real-machine results and untested cases. Update affected docs, changelog entries, or license notices as appropriate.
