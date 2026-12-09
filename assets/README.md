# 应用图标

`PowerDock.ico` 是应用、任务栏和安装器图标；托盘图标仍按设备和电量动态绘制。

## 设计

图标是一节满电电池和三格电量，透明背景，石墨色机身、银色边框和浅银色电量格。没有背景块、文字或外阴影，小尺寸下也能看清。

`PowerDock.svg` 是可编辑源文件，`PowerDock.png` 是 256px 透明导出。ICO 内含 16、20、24、30、32、36、40、48、60、64、72、80、96、128 和 256px 共 15 个尺寸。

## 保留的 Fluent 资源

旧图标使用 Microsoft Fluent System Icons 的 `Battery Charge 24 Filled`，提交为 `67e6dec1ee956af3ab4c746a2b3bb6a2e5520a44`。当前应用图标已改为原创几何，旧 SVG 不再随仓库保留；许可仍在 `FLUENT-ICONS-LICENSE.txt`。

设备卡片的充电闪电沿用同提交的 `Flash 16 Filled` 几何，保存在 `fluent-flash-filled.svg`；运行时由 WinUI Path 绘制。

## 重新生成

```powershell
uv run scripts/build/generate-app-icon.py
```

生成器只用于开发，依赖 resvg-py 和 Pillow；运行应用不需要 Python。
