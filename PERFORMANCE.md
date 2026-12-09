# 性能检查

PowerDock 常驻后台。没有界面交互时，应尽量不唤醒 CPU，不持续分配内存；
设备查询仍须按设置完成，断开、超时和取消的行为不能因优化而改变。

## 固定场景

| 场景 | 命令 | 用途 |
| --- | --- | --- |
| 模拟后台空闲 + CLI | `./scripts/performance/test-performance.ps1` | CI 资源预算和命令行回归检查 |
| 仅后台 / 仅 CLI | 同上，传 `-Suite idle` / `-Suite cli` | 本地只验证受影响部分 |
| 设置页导航 | `./scripts/performance/profile-ui.ps1` | WinUI 布局、渲染操作和资源分析 |
| 真实设备后台 | `./scripts/performance/measure-runtime.ps1 -CoreProcessId <PID> -DurationSeconds 600 -OutputPath target/hardware-idle.json` | 指定设备、设置下的实机验收 |
| 设备元数据发现 | `./scripts/performance/measure-discovery.ps1 -Executable ./target/release/powerdock.exe -OutputPath target/discovery.json` | 发现流程；不代表电量读取耗时 |

性能脚本只使用已有 Release 程序，不隐式构建。先完成相关 lint、测试和
`scripts/build/build.ps1`。输出目录必须不存在；每次结果独立保存到 `target/`。
可以用 `-Executable` 指定候选程序，用 `-OutputDirectory` 指定结果目录。

安装测量工具：

```powershell
winget install --id sharkdp.hyperfine --version 2.0.0 --exact
winget install --id Microsoft.WinAppCli --version 0.8.0 --exact
```

工具版本固定：Hyperfine 2.0.0，WinApp CLI 0.8.0。升级工具、场景或测量口径
须在同一改动中更新解析、测试和文档，重新建立基线。

## 后台预算

`test-performance.ps1` 创建自己的 `--preview --headless` 进程，确认四个模拟设备
就绪，预热 5 秒，然后按 1 秒间隔采样至少 60 秒。已有预览运行时直接失败，
不会关闭它；采样结束只终止自己创建的模拟进程。真实实例不受影响。

预算保存在 [performance-budgets.json](performance-budgets.json)：

| 指标 | 初始上限 |
| --- | ---: |
| 平均 CPU，按单个逻辑 CPU 计 | 0.5% |
| 采样私有内存峰值 / 首尾增长 | 16 MiB / 2 MiB |
| 采样工作集峰值 | 64 MiB |
| 句柄首尾增长 / 采样线程峰值 | 16 / 16 |
| `--version`、`agent capabilities` 平均耗时 | 各 500 ms |

这些是本项目的初始回归上限，供共享 CI 发现忙循环、大量分配和明显变慢；
不是微软给出的合格线，也不是允许日常维持在上限的性能目标。调整预算必须附
原始样本、原因和至少五次同条件测量；不能为了让失败通过而自动提高上限。

CPU 使用累计进程 CPU 时间除以实际采样时长；100% 表示占满一个逻辑 CPU，
不再除以机器核数。低占用时计时分辨率可能使短测结果为 0，这不等于进程
绝不消耗 CPU。私有内存、工作集分别记录；工作集含可共享/文件页，不能当作
独占内存。首尾增长不等于泄漏，采样峰值也可能漏掉短暂尖峰。

时长不足、采样缺口超过 5 秒、关键字段缺失、命令非零退出或预算超限都失败。
失败也保留 `summary.json`、`summary.md` 和已完成的原始数据。
长时间观察可传 `-DurationSeconds 600`；不能把不同测量时长的增长量直接比较。

此场景隔离了框架的空闲成本，**不访问真实设备，也不验收真实监控、更新网络、
托盘界面或通知的成本**。实际发布涉及这些路径时，必须另外测量对应场景。
`ui_processes_in_session` 只统计同会话 UI 数量，不能据此归因某个 core 创建了 UI。

## CLI 基准与基线

CLI 耗时由 Hyperfine 测量：无中间 shell，输出经管道接收，预热 3 次，
每项记录 20 次。`cli.json` 保留逐次数据、均值和标准差，`cli.md` 是工具生成的
摘要。命令失败不能进入成功样本；不要用 `--ignore-failure`。

```powershell
./scripts/performance/test-performance.ps1 -OutputDirectory target/perf-before
# 构建下一版候选程序，再测；旧结果不能覆盖。
./scripts/performance/test-performance.ps1 -OutputDirectory target/perf-after -BaselineDirectory target/perf-before
```

`summary.json` 记录场景版本、预算哈希、二进制 SHA256、源码提交与工作区状态、
Windows、CPU 和采样时长。仅接受成功、版本/口径/时长一致的基线；缺少兼容基线
时仍检查绝对预算。截断或损坏的基线会提示并忽略，不能中断本次测量的报告。
比较前核对机器、电源模式、设备、诊断开关和运行负载。
脏工作区的提交号不能唯一标识源码，复现实验时要保留对应源码。

CI 先用 `actionlint` 检查工作流，再用 `dorny/paths-filter` 选择后台、构建、
资源和性能工具相关改动；普通文档改动跳过 Windows 构建，纯前端改动不运行
后台性能套件。手动 CI 则始终运行。复用同一次 Release 构建，
不重复构建基线。正常提交钩子仅做快速工作流回归测试，不做一分钟采样。
发布标签的构建跳过额外性能工具安装。

`actions/cache` 保存通过检查的 `main` 基线，PR 只读。失败和 PR 不更新基线。
原始测量结果上传为保留 30 天的 CI artifact，并写入 Job Summary；缓存可能被
清理，不能代替长期报告。共享 runner 的差异只供比较，不按单次百分比涨幅阻断。
要宣称小幅提升，须在同一机器、相同条件下交替测量两个版本并检查离散程度。

## WinUI 分析

`profile-ui.ps1` 创建独立的设置页预览，检查实际 UIA 选择器，循环三次
“通知 → 关于 → 常规”，等待目标控件出现。主题默认 dark；用 `-Theme light`
单独录制浅色。脚本只导航，不改设置或下载更新。

WinApp CLI 负责 ETW 采集和解码。脚本加上 `scenario-start` / `scenario-end`
标记，在关闭窗口前停止采集，再导出同一区间的 summary、hotspots 和 resources。
原始 ETL、命令返回和错误保留在结果目录；覆盖不足、提前停止或 UIA 失败不能
记为有效采集。成功仅表示场景和覆盖有效，热点仍需要分析。

这是附加到已运行 UI 的导航分析，不包含完整启动。UI 操作区间包含 UIA 调用及
固定等待，不是用户感知延迟；Frame/Layout/RenderWalk 是 UI 侧操作耗时，
不能据此声称 GPU 耗时、显示 FPS 或输入到显示的延迟。16.67 ms 热点阈值用于
调查，不作为当前共享 CI 的帧率门禁。

本地原始轨迹不自动上传。手动 CI 勾选 `profile-ui` 可重复执行此场景，上传
分析 JSON 和顶层命令诊断（含失败输出）；`capture/` 原始记录和 ETL 留在 runner。
需要分享本地原始轨迹时先检查路径和内容。

## 实机验收

记录二进制哈希、Windows/CPU、设备与连接方式、轮询间隔、供电状态、诊断和更新
开关。分别观察：无设备空闲、有设备轮询、连接/断开、休眠恢复、打开/关闭界面、
通知显示/结束。关闭 UI 后至少采样 10 分钟；泄漏调查延长到 30 分钟以上，观察
是否重复增长，并用事件/分配证据追因。不要把打开着 UI 的 core 样本当作整应用
后台成本，也不要把不同二进制、不同设备的两个结果当作 A/B。

不得用清空工作集、关闭必须的设备检测或牺牲取消/超时语义来改善数字。
先减少无变化快照、重复解析和不必要唤醒，按证据处理热点。

## 采用的公开做法

- [Microsoft：规划与测量性能](https://learn.microsoft.com/en-us/windows/apps/develop/performance/planning-measuring-performance)：定义可量化目标，减少空闲轮询，释放不用的资源和事件订阅。
- [Microsoft WinApp CLI：WinUI 性能](https://github.com/microsoft/WinAppCli/blob/main/docs/guides/winui-performance.md)：有界录制、场景标记、覆盖检查、同范围分析和原始证据。
- [Microsoft Intelligent Terminal：性能基准](https://github.com/microsoft/intelligent-terminal/blob/main/test/e2e/README.md#pane-context-performance-benchmark)：固定边界、预热、重复样本、二进制来源和有效性检查；只对已测边界下结论。
- [Hyperfine](https://github.com/sharkdp/hyperfine/tree/v2.0.0)：复用进程基准、统计与导出；本仓库只补场景组织和预算判断。
