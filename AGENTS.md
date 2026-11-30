# Repository Guidelines

## Project Structure

- `src/` contains the Rust background process, agent CLI, device discovery, settings, and updates. Device integrations live in `src/adapters/`.
- `ui/` contains the C++/WinRT and WinUI 3 frontend. UI changes should use the existing Rust-to-UI IPC.
- `assets/` holds icons, `locales/` holds English and Simplified Chinese strings, and `vendor/` holds third-party code and license notices.
- `scripts/` and `build_support/` handle builds, checks, packaging, and resource generation. `target/`, `dist/`, and `app/` are local output or trial directories.

## Build and Run

Use Windows 11 24H2 or newer (x64), PowerShell 7, the Rust toolchain pinned in `rust-toolchain.toml`, and Visual Studio 2026 with the v145 C++ desktop toolset and Windows SDK 26100.

- `pwsh -NoProfile -File scripts/check.ps1` checks locale parity, Rust formatting, Clippy warnings, and Rust tests.
- `pwsh -NoProfile -File scripts/build.ps1` runs those checks and builds the release backend and WinUI frontend.
- `./target/release/powerdock.exe --preview` opens the UI with simulated data. Keep the sibling `ui/` directory alongside the executable.

## Coding Style

Use four spaces by default and two for YAML, XAML, `.vcxproj`, and `.props` files. Use `cargo fmt` for Rust and the repository’s `.clang-format` for C++. Follow Rust `snake_case` for functions and modules, and match neighboring C++ names. Keep translation keys and placeholder names aligned across both locale JSON files. Generate `.resw` files with `scripts/generate-resources.ps1`.

## Testing

Use Rust’s built-in `#[test]` framework. Put regression tests alongside the owning module, following its `tests.rs` or inline `#[cfg(test)]` pattern. Use descriptive names and run `cargo test --locked` or `cargo test --locked <filter>`. For protocol changes, test on real hardware and follow [CONTRIBUTING-DEVICES.md](CONTRIBUTING-DEVICES.md).

## Commits and Pull Requests

Follow the existing `feat: initial PowerDock public preview` example with a short, descriptive subject. Use the [PR template](.github/pull_request_template.md) to explain the problem, behavior change, and checks run. For build or packaging changes, verify the full package. For device protocol or Windows interaction changes, report real-machine results and untested cases. Update affected docs, changelog entries, or license notices as appropriate.
