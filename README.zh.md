# PowerDock

[English](README.md) | 简体中文

![开发预览](https://img.shields.io/badge/status-0.3.0--preview.7-orange)
![Windows 11 x64](https://img.shields.io/badge/Windows-11%20x64-0078D4)
![License: MIT](https://img.shields.io/badge/license-MIT-green)

PowerDock 是使用 Rust 和 WinUI 3 编写的原生 Windows 11 设备电量工具，支持多品牌、多连接方式的电量查看与低电量提醒。

> **非官方项目**
>
> PowerDock 是独立开源项目。产品名称和商标归各自所有者。

## 功能

- **托盘电量**：显示在线设备中的最低电量。
- **多设备**：最多同时监测 16 台设备，最多 4 路并行读取。
- **低电量提醒**：支持 Windows 通知和 NVIDIA 风格弹窗，可设全局和单设备阈值。
- **原生界面**：支持中英文、系统主题、高对比度和减少动画。
- **Agent CLI**：查看设备、设置和能力，支持 JSON 输出。
- **高性能**：Rust 和 WinUI 3 编写，高性能同时极低后台占用。

## 系统要求

Windows 11 24H2（x64）或更新版本。

## 下载与运行

在 [Releases](https://github.com/jiazengp/powerdock/releases) 下载 `PowerDock-win-x64-preview-Portable.zip` 或 `PowerDock-win-x64-preview-Setup.exe`。

- 便携版：解压到固定目录，运行 `PowerDock.exe`；更新时保留旁边的 `current` 文件夹和 `Update.exe`。
- 安装版：用于测试安装、升级和卸载。
- 用 `SHA256SUMS` 或对应的 `.sha256` 文件核对下载。

## Agent CLI

```powershell
powerdock agent capabilities
powerdock agent devices list
powerdock agent profiles list
```

便携版先在程序目录执行一次 `.\powerdock.exe agent path install`，再重开终端。`agent path status` 查看注册状态，`agent path remove` 撤销；它只修改当前用户的环境变量。

用 `powerdock agent --help` 查看全部命令。

## 隐私

PowerDock 只读取外设信息和电量。设置、设备身份和日志都保存在本机，不会自动上传。

## 已知限制

- 测试版未签名，SmartScreen 可能提示发布者未知。
- 支持范围取决于型号、连接方式和固件。
- 厂商软件可能暂时占用设备接口，导致读不到电量。
- 缓存、过期读数或未知充电状态不会触发低电量提醒。

读不到电量时，先确认设备已开机并连接，再点 **刷新所有设备**。如果 Windows 能看到设备但 PowerDock 没有匹配协议，见[设备不支持？交给 Agent](docs/UNSUPPORTED-DEVICES.md)。仍有问题请带上型号、连接方式和复现步骤[反馈](https://github.com/jiazengp/powerdock/issues)。

## 参与贡献

- 开发、检查和发布：[CONTRIBUTING.md](CONTRIBUTING.md)
- 第三方代码与许可：[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

## 许可证

PowerDock 使用 [MIT 许可证](LICENSE)。
