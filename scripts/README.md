# Scripts

脚本按用途分组。入口脚本放在对应目录根部，共享代码只放在 `lib/`。

| 目录 | 用途 |
| --- | --- |
| `dev/` | 日常开发循环：检查、格式化、安装 Git 钩子 |
| `build/` | Release 构建、WinUI 构建、资源生成、许可证收集、C++ 分析 |
| `test/` | 应用级冒烟测试和脚本工作流自测 |
| `performance/` | 运行时采样、CLI 预算、WinUI 性能采集 |
| `package/` | 便携包、Velopack 更新包和安装包验证 |
| `lib/` | 多个脚本共享的进程、路径、版本和 locale 辅助函数 |

常用入口：

```powershell
pwsh -NoProfile -File scripts/dev/check.ps1
pwsh -NoProfile -File scripts/dev/fix.ps1
pwsh -NoProfile -File scripts/build/build.ps1
pwsh -NoProfile -File scripts/dev/install-hooks.ps1
```

更新卡片的 mock 测试覆盖中英文、浅深主题和减少动画；加 `--keep-open` 可保留下载中预览窗口：

```powershell
pwsh -NoProfile -File scripts/test/test-ui.ps1 -Executable target/release/ui/PowerDockUI.exe -Pages updates
./target/release/ui/PowerDockUI.exe --preview --smoke-updates --keep-open --theme light
```

发布相关：

```powershell
pwsh -NoProfile -File scripts/package/package.ps1 -MetadataPath target/package.json
pwsh -NoProfile -File scripts/package/test-package.ps1 -MetadataPath target/package.json
pwsh -NoProfile -File scripts/package/package-updates.ps1 -MetadataPath target/package.json
pwsh -NoProfile -File scripts/package/test-managed-package.ps1
pwsh -NoProfile -File scripts/package/test-setup-package.ps1
```

性能相关：

```powershell
pwsh -NoProfile -File scripts/performance/test-performance.ps1
pwsh -NoProfile -File scripts/performance/profile-ui.ps1
```

`test/` 中以 `test-*-workflow.ps1` 结尾的脚本验证脚本自身的选择、fixture 和失败传播逻辑，由 `dev/check.ps1` 调用；其余 `test-*.ps1` 针对构建产物运行。新增脚本时先复用 `lib/Common.ps1` 和 `lib/Locales.ps1`，不要在主目录新增平铺文件。
