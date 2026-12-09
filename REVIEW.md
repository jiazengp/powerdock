# 改动审查

格式和静态检查通过以后，仍要沿调用链检查输入、状态变化、外部效果和失败清理。
按 [STYLE.md](STYLE.md) 判断规则，按 [PERFORMANCE.md](PERFORMANCE.md) 验证性能。

## 必须守住的行为

| 改动路径 | 需要逐项核对的语义 | 对应验证 |
| --- | --- | --- |
| `src/adapters/`、`src/monitor/` | 身份和接口匹配；回复长度/类型/范围；I/O 有 deadline；取消完成前缓冲区仍存活；并发查询有上限；断开不会留下旧电量 | 所属模块测试；改设备协议另附实机结果 |
| `src/ui/host*`、`src/ui/snapshot.rs`、`src/agent/` | 拓扑事件在队列满时仍能恢复；分页固定 revision；过期标识不改错设备；IPC 字节数和返回类型有边界；缺失 host 与业务失败的退出码不同 | `cargo test --locked`、`scripts/test/test-agent.ps1`；相关 native ignored 测试 |
| `src/settings*`、更新模块 | 校验后再保存；保存失败保留旧配置；预览不写真实设置；更新验证成功后才能替换；失败路径可回退 | 设置/更新单测；打包或更新改动运行现有包验证脚本 |
| `ui/*.cpp`、`ui/*.h` | 原生资源只有一个 RAII 所有者；借用对象不被提前释放；协程跨挂起保活；异步回调不捕获悬空 `this`；系统事件先排队再访问 UI；Closed 撤销订阅并停 timer | clang-tidy、`scripts/test/test-ui.ps1`；涉及异步回调时实际触发关闭和跨线程路径 |
| Rust / WinUI JSON | 新增、缺失、空值、未知枚举、越界数值；嵌套字段路径和类型；读写两端一致 | `frontend_json_reads_match_the_host_paths_and_types` 与实际页面冒烟 |
| 循环、timer、缓存、日志、快照、XAML | 无变化时是否仍解析/分配/绘制；关闭界面后是否仍唤醒；容器是否有界；优化是否改变顺序、错误或取消行为 | 性能套件及相关回归测试；真实设备成本单独记录 |

`unsafe` 必须检查完整调用契约，包括失败和析构分支。`// SAFETY:` 是论据，
不是证据本身；核对长度、对齐、有效期、别名和线程要求。不能用新增 lint 豁免
代替修正所有权。WinRT 弱引用只能防悬空，不能赋予跨线程访问 UI 的权限。

## 选择检查

快速入口是 `scripts/dev/check.ps1`；构建和静态分析用 `scripts/build/build.ps1`。
按改动范围复用已完成检查，只重跑覆盖新改动的部分；CI 仍跑全量语言检查。
修改性能脚本/预算先跑 `scripts/test/test-performance-workflow.ps1`，再执行受影响的
真实场景。改 UI 后运行 `scripts/test/test-ui.ps1 -Executable ./target/release/ui/PowerDockUI.exe`。

涉及消息队列与设备拓扑时，显式执行这些桌面测试：

```powershell
cargo test --locked native_periodic_timer_drains_topology_without_a_device_timer -- --ignored
cargo test --locked native_device_change_survives_a_full_worker_queue -- --ignored
cargo test --locked native_policy_inventory_roundtrip -- --ignored
```

不能把模拟数据或 ignored 测试未执行当成实机验证。构建/打包变更要通过现有完整
包检查；设备协议按 [CONTRIBUTING-DEVICES.md](CONTRIBUTING-DEVICES.md) 验证。

## 发现与复审

评审先固定提交、差异、相关未跟踪源码和原始需求；脏工作区保留可复现版本。
检查调用者、边界条件和清理分支，工具已处理的格式不重复争论。
独立审查按风险安排；无法获得独立审查时明确标注，不把自查称作独立复审。

每个问题必须有实际触发条件、文件位置、预期与实际行为、影响和可复现证据。
先验证候选问题，再按严重程度报告；区分新增问题、既有问题和未验证推测。
修复后只复审新差异和未决项，同一轮工作最多三轮，避免无限扩大范围。

报告写明命令、覆盖版本、完成状态、退出码和未覆盖项。本地通过不能代替远程 CI
通过；静态审查不能代替真实设备、安装包或长时间资源采样。
