# 原生前端来源与结构

WinUI 应用/工程生命周期改编自 MIT 许可的 Microsoft WindowsAppSDK-Samples 自包含、非打包 C++ 示例，固定在提交
`f1be017f26a0feae4c8dc805748eab0a1f7b4fc6`：

https://github.com/microsoft/WindowsAppSDK-Samples/tree/f1be017f26a0feae4c8dc805748eab0a1f7b4fc6/Samples/SelfContainedDeployment/cpp/cpp-winui-unpackaged

原始许可保留在 `UPSTREAM-LICENSE.txt`。Windows App SDK 的再分发受其包条款约束；构建时会把随包声明复制到 `licenses/`。具体包版本锁定在 `packages.lock.json`。

## 依赖

- Windows App SDK WinUI 2.6.5
- C++/WinRT 2.0.240405.15
- Visual Studio 2026 x64 工具
- Windows SDK 26100

`win10-x64` 是 NuGet 的工具标识，不是目标系统版本。应用目标为 Windows 11 build 26100 或更新版本。拆分包避免带入未使用的 AI、ML、Widgets 和 Search 组件；不需要 WebView 或 .NET 应用运行时。

## 源码分组

参考 [WinUI Gallery](https://github.com/microsoft/WinUI-Gallery/tree/main/WinUIGallery) 将启动入口与页面、共享辅助代码分开的做法，按本项目职责分组：

| 位置 | 职责 |
| --- | --- |
| 根目录 | 应用入口、XAML 窗口、背景材质、预编译头和工程配置 |
| `core/` | 命令行解析、IPC 标记、设备显示值、行同步和诊断辅助 |
| `devices/` | 设备卡片、充电显示、共用菜单和忽略/恢复操作 |
| `shell/` | 托盘菜单、紧凑面板、窗口布局和通知图标 |
| `settings/` | 设置页面、偏好更新和页面切换 |
| `smoke/` | 页面导航与紧凑面板冒烟场景 |

窗口入口和生成类保持在根目录；同一功能的代码放在一起。紧凑面板和完整窗口复用 `devices/` 与 `core/` 的逻辑，业务状态和持久化仍由 Rust 后台负责。

## 当前界面

- 使用公开的 `TitleBar`、扩展内容、原生窗口按钮和 Mica。
- 设置页使用顶部 `NavigationView`，包含常规、提醒和关于；标题栏左侧可返回设备总览。
- 设备页顶部保留刷新、排序和设置按钮；`MenuFlyout` 使用真实 WinUI 控件。
- 不使用私有 uxtheme、InputSiteWindowClass 补丁或全局 Hook。
- 页面复用具名内容，通过原生 `ContentThemeTransition` 切换；卡片仅在新增时入场，位置变化使用 `RepositionThemeTransition`，普通快照不会重播入场。
- 设置项统一按标题、说明、控件的顺序从上到下排列；文字使用 WinUI 文字样式和系统语义画刷。

## 语言与主题

- 本地 MRT 资源上下文支持在系统、简体中文和 English 之间即时切换。
- 文案来自共享的 `locales/*.json`，由 `scripts/build/generate-resources.ps1` 生成 `.resw`。
- 控件使用 `ThemeResource` 和高对比度画刷，保留原生焦点和键盘语义。
- `--preview --theme light|dark` 只影响预览；正式后台保存系统、浅色或深色偏好。

## 进程生命周期

- 界面按需启动，关闭后进程退出；最小化保留原生任务栏窗口。
- Rust 后台独立监测，不依赖界面存活。
- `--keep-open` 使用更宽的检查布局，但仍保留真实后台状态和父进程校验。
- `--preview` 是隔离的模拟界面，拒绝真实设置写入。

## 紧凑面板

- 左键托盘打开独立的 WinUI 次级窗口，使用 DesktopAcrylicController 的 Thin 材质。
- 默认显示 5 台设备，可展开；展开状态与完整窗口共享设置。
- “设置 → 常规 → 使用紧凑托盘面板”默认开启；关闭后左键托盘打开完整窗口，右键菜单不变。

## 官方参考

- [Title bar customization](https://learn.microsoft.com/en-us/windows/apps/develop/title-bar)
- [Windows App SDK](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/)
