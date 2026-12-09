# PowerDock

English | [简体中文](README.zh.md)

![Development preview](https://img.shields.io/badge/status-0.3.0--preview.7-orange)
![Windows 11 x64](https://img.shields.io/badge/Windows-11%20x64-0078D4)
![License: MIT](https://img.shields.io/badge/license-MIT-green)

PowerDock is a native Windows 11 app built with Rust and WinUI 3. It shows peripheral battery levels in the tray and warns you when a device is low.

> **Unofficial project**
>
> PowerDock is an independent open-source project. Product names and trademarks belong to their respective owners.

## Features

- **Tray battery level**: shows the lowest battery level among connected devices.
- **Multiple devices**: monitors up to 16 devices, with up to 4 parallel reads.
- **High performance**: built with Rust and WinUI 3 for high performance and minimal background resource usage.
- **Low-battery alerts**: supports Windows notifications and NVIDIA-style popups, with global and per-device thresholds.
- **Native UI**: supports Chinese and English, system themes, high contrast, and reduced motion.
- **Agent CLI**: lists devices, settings, and capabilities with JSON output.

## Requirements

Windows 11 24H2 (x64) or later.

## Download and run

Download `PowerDock-win-x64-preview-Portable.zip` or `PowerDock-win-x64-preview-Setup.exe` from [Releases](https://github.com/jiazengp/powerdock/releases).

- Portable: extract to a fixed folder and run `PowerDock.exe`; keep the adjacent `current` folder and `Update.exe` for updates.
- Installer: use it to test installation, upgrades, and uninstallation.
- Verify downloads with `SHA256SUMS` or the matching `.sha256` file.

## Agent CLI

```powershell
powerdock agent capabilities
powerdock agent devices list
powerdock agent profiles list
```

For the portable build, run `.\powerdock.exe agent path install` once, then reopen the terminal. `agent path status` shows the registration, and `agent path remove` removes it. This only changes the current user's environment variables.

Run `powerdock agent --help` for all commands.

## Privacy

PowerDock only reads peripheral information and battery levels. Settings, device identities, and logs stay on your PC and are not uploaded automatically.

## Known limitations

- The preview is unsigned, so SmartScreen may warn that the publisher is unknown.
- Support depends on model, connection type, and firmware.
- Vendor software may temporarily block battery reads.
- Cached or stale readings and unknown charging states do not trigger low-battery alerts.

If a battery level is missing, check that the device is on and connected, then select **Refresh devices**. If Windows can see the device but PowerDock has no matching protocol, see [Trying local adaptation with an Agent](docs/UNSUPPORTED-DEVICES.md). If the problem persists, [open an issue](https://github.com/jiazengp/powerdock/issues) with the model, connection type, and steps to reproduce.

## Contributing

- Development, checks, and releases: [CONTRIBUTING.md](CONTRIBUTING.md)
- Third-party code and licenses: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

## License

PowerDock is licensed under the [MIT License](LICENSE).
