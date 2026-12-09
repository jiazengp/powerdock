# PowerDock 工程规范

本文规定 PowerDock 的代码约定和合并检查，适用于手写 Rust、C++、XAML 和开发脚本。
第三方代码和生成文件遵循各自的上游约定。偏离本文的规则时，按第 8 节记录理由。

## 1. 规则来源与适用范围

以下资料用于解释规则的依据。发生冲突时，以本文明确列出的项目约定为准，
不得把外部规范的全部条款自动视为本项目要求。

| 范围 | 基线 |
| --- | --- |
| C++ 语言与库 | [Google C++ Style Guide](https://google.github.io/styleguide/cppguide.html)、[C++ Core Guidelines](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines) |
| C++ 静态分析 | [Microsoft C++ Core Guidelines checkers](https://learn.microsoft.com/cpp/code-quality/using-the-cpp-core-guidelines-checkers)、[MSVC C++ 代码分析](https://learn.microsoft.com/cpp/code-quality/code-analysis-for-cpp-code-quality) |
| WinUI 3 / C++/WinRT | [WinUI 3 文档](https://learn.microsoft.com/windows/apps/winui/winui3/)、[Windows App SDK Samples guidelines](https://github.com/microsoft/WindowsAppSDK-Samples/blob/main/docs/samples-guidelines.md) |
| Rust | [Rust Style Guide](https://doc.rust-lang.org/style-guide/)、[Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)、[Microsoft Rust 正确性规范](https://microsoft.github.io/rust-guidelines/guidelines/correctness/index.html) |
| Rust 静态分析 | `rustfmt`、[Clippy lint 列表](https://rust-lang.github.io/rust-clippy/master/) |
| 依赖与供应链 | [cargo-deny](https://embarkstudios.github.io/cargo-deny/) |

本仓库按现有实现保留以下约定：

1. **C++ 命名沿用本项目的 WinUI 代码**：类型、函数、事件处理器用
   `PascalCase`，局部变量、参数和数据成员用 `camelCase`，仅 XAML 生成字段
   使用 `m_`。这是项目约定，不是 C++/WinRT 的语言限制。Google 的普通函数同样
   使用 `PascalCase`；本项目与它的差异主要在变量、成员和常量命名。
2. **C++ 静态分析以 clang-tidy 为主**：分析使用实际 MSBuild 构建的编译参数。
   SDK、NuGet 包和生成代码不作为手写代码整改；告警必须先定位来源，再修复代码
   或记录具体的工具兼容性例外。

### 1.1 行业做法与本仓库取舍

以下是可核对的公开项目做法。右列是 PowerDock 的选择，不代表来源项目使用
完全相同的命令、工具或检查范围。

| 来源 | 公开做法 | 本仓库采用 |
| --- | --- | --- |
| [Google Engineering Practices](https://google.github.io/eng-practices/review/reviewer/standard.html) | 以事实和已有规范评审，允许持续改进；[小 CL](https://google.github.io/eng-practices/review/developer/small-cls.html) 保持一个完整、可验证的改动，相关测试随改动提交 | 评审区分必须修复的问题与个人偏好；格式化和大规模重命名单独提交 |
| [Chromium 贡献流程](https://chromium.googlesource.com/chromium/src/+/main/docs/contributing.md) | 上传时执行 presubmit，由相关目录的维护者评审，再通过自动化验证合入 | 用现有 Git、lefthook 和 CI 衔接本地检查；按文件选择检查组，不引入 Chromium 的整套基础设施 |
| [Windows Terminal 代码约定](https://github.com/microsoft/terminal/blob/main/doc/STYLE.md) | 修改现有代码时保持一致；新代码参考 C++ Core Guidelines；Win32 资源使用 RAII，并检查 C++/WinRT 引用生存期和并发 | 沿用现有命名和句柄封装；评审检查资源释放、UI 线程和回调生存期 |
| [Visual Studio clang-tidy](https://learn.microsoft.com/cpp/code-quality/clang-tidy) | 支持 MSBuild/CMake，在成功编译后运行，允许仓库使用 `.clang-tidy` 配置 | 保留已有 `/W4 /WX`；复用真实编译参数，分析手写代码，不另建 C++ 构建系统 |
| Rust 工具与 [cargo-deny](https://embarkstudios.github.io/cargo-deny/) | `rustfmt`、Clippy 属于 Rust 工具链；cargo-deny 是独立的第三方依赖审计工具 | Rust 工具链和 cargo-deny 分别固定版本；格式、lint 与依赖政策各有一份配置 |

明确**不照搬**的做法：

- 不批量重命名已有代码来套用另一份 style guide；命名按第 3.2 节执行。
- 不照搬大型项目的构建集群或缓存系统。当前检查规模适合直接使用 Cargo/MSBuild
  的增量构建，并对昂贵的 clang-tidy 做保守的文件选择。
- 不把全量 clang-tidy 放进 pre-commit；C++ 静态分析耗时是分钟级，放在本地
  构建和 CI，提交钩子只做格式和快速检查。
- 不允许修改 `ui/Generated Files/`、`ui/packages/`、生成的 `.resw` 或
  `vendor/` 第三方源码来“修 lint”；应修改生成输入、配置或上游依赖。

规则级别：

- **必须**：违反即不能合并；可机械判断的规则由工具检查，其余由评审检查。
- **应当**：默认遵守；偏离时在 PR 写明理由和替代保障。
- **可以**：允许的选择，不构成缺陷。

## 2. 门禁与本地工作流

### 2.1 唯一入口

| 命令 | 用途 | 强制程度 |
| --- | --- | --- |
| `pwsh -NoProfile -File scripts/check.ps1` | 工作流回归、locale、Rust、C++ 格式、依赖 | 必须通过 |
| `pwsh -NoProfile -File scripts/check.ps1 -Staged` | Git 钩子：只检查暂存区涉及的组 | 提交前 |
| `pwsh -NoProfile -File scripts/check.ps1 -Full` | 提交/推送前全量检查 | 必须通过 |
| `pwsh -NoProfile -File scripts/build.ps1` | 检查、Release 构建、按改动选择 clang-tidy | 必须通过 |
| `pwsh -NoProfile -File scripts/build.ps1 -Full` | CI/发布等价：全量 clang-tidy | 必须通过 |
| `pwsh -NoProfile -File scripts/fix.ps1` | 生成资源、格式化 Rust/C++ | 自动修复 |
| `pwsh -NoProfile -File scripts/fix.ps1 -Staged` | 只修复暂存区的 C++/资源 | 钩子使用 |

Git 钩子是便利工具，不是事实来源。`lefthook.yml` 只负责在本地快速拦截；
CI 始终执行全量检查。安装钩子：

```powershell
winget install --id evilmartians.lefthook
pwsh -NoProfile -File scripts/install-hooks.ps1
```

`install-hooks.ps1` 直接调用官方 `lefthook install`，并传播安装失败。
已设置 `core.hooksPath` 时，Lefthook 会拒绝自动安装。此时应在既有管理器中
分别接入 `lefthook run pre-commit` 和 `lefthook run pre-push`，或手动运行检查。
不得假设全局钩子会转发 `.git/hooks/`；两个事件都要验证。不要用
`--force` 或 `--reset-hooks-path` 覆盖用户现有的 gitleaks 等钩子。

### 2.2 只跑必要的检查

`check.ps1` 不维护文件内容指纹或 `target/*-state.json`。快速检查本身足够便宜，
额外的自研缓存只会制造“缓存过期但显示通过”的风险。

- `-Staged` 按暂存输入选择工作流回归、locale、Rust、C++ 格式和依赖检查。
  只改 C++ 时，额外运行 Rust/WinUI JSON 契约测试，不重复运行 Rust 格式和
  Clippy。修改 `.clang-format` 时检查全部 C++ 文件；`fix.ps1 -Staged` 仍只
  格式化暂存文件，需批量迁移格式时显式运行 `fix.ps1` 并审查结果。
- 提交钩子的依赖检查使用 `cargo-deny --locked --offline check`。缺少依赖或
  公告数据库时直接失败，先运行 `cargo deny --locked fetch` 准备缓存；不得将
  缓存检查描述为“已检查最新公告”。普通全量检查、pre-push 和 CI 会联网更新公告。
- 自动工作流在 `build.ps1` 中运行 clang-tidy。没有 `ui/` 或 lint 配置改动时跳过；
  只有 `ui/*.cpp` 改动时只分析这些翻译单元；头文件、XAML、工程文件、
  `.clang-tidy`、构建/分析脚本、根目录 `Directory.Build.props`/`.targets`
  或删除 UI 文件会触发全量分析。
- `CI` 为真或传 `-Full` 时，`build.ps1` 不做局部选择，始终全量运行
  `clang-tidy`。
- **禁止**仅凭源文件指纹、时间戳或“上次通过”标记跳过 clang-tidy；这些信息
  没有覆盖头文件、SDK 和编译选项的变化。复用 Cargo/MSBuild 的增量产物；
  本脚本对共享输入采用上述全量策略，不额外维护一套依赖图。
- **必须**把失败传播到进程退出码。检查脚本同时检查 PowerShell 状态和原生
  退出码；日志里出现 `warning:`、`error:` 也不能当作通过。

## 3. C++ / WinUI 3

### 3.1 格式、头文件和包含

- **必须**使用 `.clang-format`（Microsoft 基线，100 列）。不得手工对齐或
  在提交中混入无关的格式化改动。
- **必须**在实现文件第一行包含 `pch.h`，随后是自身头文件，再按标准库、
  WinRT/Windows、项目头文件分组。头文件不得使用 `using namespace`。
- **必须**使用 `#pragma once`。文件名与主类型一致；新增实现细节放匿名
  命名空间或 `private`。
- **禁止**修改生成文件：`ui/Generated Files/`、`ui/packages/`、生成的
  `.resw` 和 `vendor/` 中的第三方源码。修改输入后重新生成，或把修复提交给
  上游。
- **应当**遵循 include-what-you-use：只包含当前文件直接使用的声明；不要
  依赖 `pch.h` 提供业务类型。
- **必须**保持头文件自包含。当前 `clang-tidy` 通过包含它的 `.cpp` 检查
  头文件；仓库没有单独的头文件编译门禁，因此新增头文件必须至少被一个
  `.cpp` 包含并由构建覆盖。

### 3.2 命名

- **必须**让类型、函数、事件处理器使用 `PascalCase`。
- **必须**让局部变量、参数和数据成员使用 `camelCase`；只有 XAML 生成字段
  使用 `m_`。不要给手写成员加 `m_`。
- **必须**让布尔变量读起来像判断：`visible`、`hasAnchor`、`isReady`；
  禁止 `flag`、`status`。
- **禁止**在名字中编码类型（`strName`、`pDevice`），Win32 句柄名
  （`hwnd`、`hIcon`）除外。
- 修改已有文件时保持相邻命名一致；新代码不得混用 `snake_case` 变量或
  `kConstant` 常量命名。

### 3.3 类型、初始化与所有权

- **必须**初始化所有标量和聚合成员，优先使用 `{}`；不得留下未初始化状态。
- **必须**用 `nullptr`，禁止用 `NULL` 或 `0` 表示空指针。
- **必须**使用 C++ 风格转换；禁止 C 风格 `(T)x`。
- **禁止**裸 `new`/`delete`、`malloc`/`free`。用值语义、`std::unique_ptr`、
  `std::shared_ptr`、`std::array`、`std::vector`、`std::span` 或 RAII 句柄。
- **必须**用 `constexpr` 定义编译期常量，不用宏定义常量。
- **必须**用 `std::optional` 表达“可能没有值”，不要用魔法数字、空字符串或
  `-1` 充当缺失值。
- **应当**用 `auto` 消除冗长类型名；接口边界和语义不明确处写显式类型。
- **必须**让不抛异常的函数标 `noexcept`；重写函数写 `override`；必须检查
  结果的函数标 `[[nodiscard]]`。
- **必须**检查 WinRT/Win32 调用的返回值。WinRT 边界用
  `winrt::check_hresult`/`winrt::check_bool`；只在能恢复或能添加上下文的边界
  捕获 `winrt::hresult_error`，不得静默吞掉 `HRESULT`。
- **禁止**新增可变全局状态；确有进程级单例需求时，集中在既有 host/state
  模块并说明线程约束。

### 3.4 函数、错误和线程

- **必须**让函数只做一件事。参数超过 5 个或布尔参数超过 1 个时，改用
  结构体或枚举，不要继续加参数。
- **必须**捕获具体异常类型（`winrt::hresult_error`、`std::exception`）；
  `catch (...)` 只能出现在窗口过程或线程边界，并写明理由。
- **禁止**空 `catch`。确实需要忽略时写理由并显式
  `static_cast<void>(0);`，否则 `bugprone-empty-catch` 必须失败。
- **禁止**用异常做正常控制流。设备超时、忙、断开走返回值或状态。
- **必须**只在 UI 线程操作 XAML 对象；后台结果通过
  `DispatcherQueue`/`Dispatcher` 回到 UI 线程。
- **禁止**在窗口过程、布局回调、计时器或 UI 线程中做阻塞 I/O 或长计算。

### 3.5 WinUI、XAML 与可访问性

- **必须**优先使用 `x:Bind`；只有确实需要运行时动态路径时才用 `Binding`。
- **必须**把样式和可复用资源放入 `ResourceDictionary`，不要复制同一组属性。
- **必须**对高频刷新先比较 key 或值；没有变化时不重建资源、不重设文本。
- **必须**增量更新列表；禁止无理由清空并重建整张表。
- **必须**尊重系统动画设置和 `reduce_motion`；关闭动画时直接到终态。
- **必须**给所有交互控件可读名称；图标按钮至少设置
  `AutomationProperties.Name`。纯装饰元素设 `AccessibilityView="Raw"`。
- **必须**让用户可见文案来自 `locales/*.json`，通过 `Tag="loc:Key"` 和
  `ApplyLabels()`/`Text()` 获取。禁止在 XAML 或 C++ 中写死用户文案。
- **必须**保证键盘可达：可 Tab、焦点可见、Enter/Esc 行为符合 WinUI 约定；
  状态提示使用 `LiveSetting="Polite"`。

### 3.6 clang-tidy 与例外

`.clang-tidy` 是唯一静态分析配置，`WarningsAsErrors: '*'` 必须保持。
当前只启用与本项目相关的检查族；C++/WinRT 生成代码的已知误报在配置中用
注释说明，不得把 `ui/` 之外的第三方头文件加入 `HeaderFilterRegex`。

`NOLINT` 是例外申请，不是消音器。每行最多一个抑制，必须写成：

```cpp
// NOLINT(rule-name): concrete reason
// NOLINTNEXTLINE(rule-name): concrete reason
```

规则名不能为空，理由必须在同一行且非空。`NOLINT: reason`、`NOLINT()`
以及一行内第二个无理由抑制都会被 `scripts/check-cpp.ps1` 拒绝。新增
例外类别必须在 PR 中单独说明，并先尝试改设计消除告警。

## 4. Rust

### 4.1 格式、命名和模块

- **必须**以 `cargo fmt` 输出为唯一格式；不得手工对齐。
- **必须**使用 `snake_case` 模块/函数、`CamelCase` 类型/枚举/trait、
  `SCREAMING_SNAKE_CASE` 常量。缩写按单词处理（`HttpClient`）。
- **必须**让文件名与模块名一致；一个文件一个主模块，`tests.rs` 例外。
- **应当**按“公开 API → 私有实现”和逻辑相邻组织代码，不为字母顺序重排。

### 4.2 Lint 是构建契约

`Cargo.toml` 的 `[lints]` 和 `clippy.toml` 是唯一配置来源。CI 不额外传
`-A`/`-W` 覆盖；改规则必须改仓库配置并在 PR 说明。

- **必须**保持 `unsafe_op_in_unsafe_fn`、`undocumented_unsafe_blocks`、`missing_safety_doc` 和
  `clippy::correctness`/`suspicious`/`perf` 为 `deny`。
- `clippy.toml` 的 `check-private-items = true` 必须保持；私有 `unsafe fn`
  同样需要安全契约，不能因为二进制项目没有公开 API 而跳过。
- **禁止**用源码里的 `#[allow(...)]` 绕过规则。确需例外时，范围限定到
  单个项，并在同一行或紧邻上一行写明理由。
- `clippy::pedantic` 不整体启用；只启用与 API 清晰度相关且不与
  Windows/FFI 命名冲突的规则。新增规则前先评估误报和维护成本。

### 4.3 `unsafe` 与错误

`unsafe` 表示该操作的内存安全条件由实现者证明。它不会关闭借用检查，也不能
代替输入校验。采用 [Microsoft M-UNSAFE / M-UNSOUND](https://microsoft.github.io/rust-guidelines/guidelines/correctness/index.html)
和 [Rust 标准库安全注释约定](https://std-dev-guide.rust-lang.org/policy/safety-comments.html)：

- **必须**先找标准库、现有依赖或 Windows 绑定提供的安全接口。例如有 `Default`
  实现的 Win32 结构体应使用它，不手写 `unsafe { zeroed() }`。
- **必须**将 `unsafe` 限于原生调用、裸指针转换或不可替代的底层封装。电量模型和
  协议匹配表已使用 `#![forbid(unsafe_code)]`；新增纯业务模块应采用同样的约束。
- **禁止**仅为缩短代码而使用 `transmute`、`get_unchecked` 或手写
  `unsafe impl Send/Sync`。性能理由必须有基准结果；线程和生存期约束必须由
  类型、同步机制及可核对的不变量证明，不能用强制转换绕开。
- **必须**缩小 `unsafe` 块的范围。像素计算、JSON 解析和业务分支放在安全代码中；
  块内有多个原生操作时，说明它们共同依赖的资源和生存期。
- **必须**让每个 `unsafe` 块紧邻上一行有 `// SAFETY:`，说明谁拥有指针、
  谁保证有效/对齐、何时释放等具体不变量。“FFI 调用”“此处不安全”不算理由。
- **必须**为每个 `unsafe fn` 写 `/// # Safety`：调用者需要保证什么。块前的
  `// SAFETY:` 则解释实现如何满足条件，两者不能互相替代。安全函数不能把
  签名和类型没有保证的裸指针、长度或线程前提偷偷交给调用者。
- 异步 I/O 的缓冲区、`OVERLAPPED` 和句柄**必须**存活到内核完成请求。
  `CancelIoEx` 只提交取消请求；释放资源前仍需等待完成。修改该封装时运行
  `adapters::device::overlapped::tests`，覆盖取消、重用和过期结果。

Clippy 检查注释和代码形态，不证明内存安全。评审仍需核对对齐、边界、别名、
线程、重入和失败路径。纯 Rust 的新底层抽象应使用 Miri 验证；本项目的真实
Win32/HID/COM 调用需用 Windows 测试和真机验证，[Miri 的平台支持](https://github.com/rust-lang/miri#limitations)
不能替代这些测试。

错误处理：

- **禁止**在生产路径对文件、句柄、协议回复或外部输入使用
  `unwrap()`/`expect()`。测试可以使用，但失败信息必须能定位输入。
- **必须**使用具体错误类型（如 `ReadError`），只在进程/CLI/IPC 边界转成
  字符串或 JSON；错误要保留操作、设备和 Win32 code 上下文。
- **必须**区分取消、超时和设备断开，不得都折叠成“读取失败”。
- **应当**实现 `std::error::Error` 并保留 `source()` 链。

### 4.4 并发与资源

- **必须**用拥有型 newtype + `Drop` 管理原生句柄；一个句柄只能有一个所有者。
- **必须**用 `Arc` 和明确的原子/锁跨线程共享；禁止 `static mut`。
- **必须**让外部 I/O 等待带 deadline，并在循环中复查取消条件。
- **禁止**在持锁期间执行阻塞 I/O 或调用用户回调。
- **应当**优先消息传递或不可变快照，减少共享可变状态。

### 4.5 测试

- **必须**把回归测试放在所属模块的 `tests.rs` 或内联 `#[cfg(test)]`。
- **必须**用描述行为的测试名，例如
  `failed_write_keeps_previous_policy`。
- **必须**让每个 bug 修复附带能复现该 bug 的测试；无法自动化的真机协议
  或系统 UI 在 PR 写明实测结果和未覆盖项。
- **必须**断言可观察行为：返回值、持久化结果、发出的 IPC 消息或状态转移。
  只断言“没有抛异常”不算回归测试。
- **禁止**在测试中使用无上限的 `sleep` 或忙等；使用可注入时钟、超时等待或
  有明确截止时间的轮询。
- **必须**让测试进程失败时返回非零退出码；不得把失败输出到日志后仍返回 0。
- **必须**在改 IPC/快照字段时通过
  `frontend_json_reads_match_the_host_paths_and_types`。该测试解析真实
  `devices[]`、`devices[].battery`、`updates`、`recent_logs[]` 等路径，
  同时检查键存在和值类型；不能只看同名键是否出现在快照里。
- **应当**让测试不依赖执行顺序、真实时间或机器状态；需要真机的标
  `#[ignore = "Explicit ..."]`。

## 5. Rust 与 WinUI 的数据契约

- 快照是 `version = 1` 的 JSON。**可以**新增字段；修改或删除字段
  **必须**同步 Rust 输出、`ui/*.cpp` 读取和契约测试。
- C++ **必须**用 `GetNamed*(L"key", default)` 读取并给出合理默认值；缺键
  不能让界面崩溃。
- 数值范围（百分比、阈值、透明度）**必须**在 Rust 侧收敛；C++ 只做展示
  转换。
- **禁止**让 C++ 依赖 Rust 的调试字符串或内部错误文本做逻辑判断；使用稳定
  枚举、状态字段或 `error_code`。

## 6. 依赖、许可证与供应链

- **必须**先使用标准库、`windows-sys` 或已有依赖；新增依赖要有明确收益。
- **必须**写具体版本约束，禁止 `*`。新增许可证必须进入 `deny.toml` 白名单，
  并同步 `THIRD_PARTY_NOTICES.md` 与 `vendor/dependency-licenses/`。
- `deny.toml` 对重复版本使用 `deny`；只允许已列出的、由上游锁定的 `skip`
  例外。新增重复依赖必须在 PR 说明原因和移除计划。
- **禁止**用 `ignore` 掩盖安全公告。无法升级时必须在 PR 写出上游结论、
  影响面和移除计划。
- **必须**让 `pwsh -NoProfile -File scripts/check.ps1` 中的
  `cargo-deny 0.22.3` 通过；CI 安装同一版本。

## 7. 评审与提交

- **必须**按 [REVIEW.md](REVIEW.md) 检查受影响调用链的完整语义，包括失败、取消、
  关闭和并发分支；lint 通过不能替代这些检查。
- **必须**按 [PERFORMANCE.md](PERFORMANCE.md) 验证涉及的性能场景。后台无变化时
  应避免重复分配、解析和 UI 派发；关闭页面后撤销订阅、停止只服务该页面的 timer。
  优化不能跳过必要设备查询或改变错误、顺序、超时与取消语义。
- 评审先检查设计、正确性、测试和可维护性，再检查工具无法判断的风格约定。
  格式由工具负责；阻塞意见必须引用规则或说明具体影响。
- **必须**让 PR 描述包含：问题、行为变化、验证命令与结果、未覆盖项。
- **必须**让一次改动解决一个可独立验证的问题，并附带相关测试。需要同时
  解释多个无关行为时，拆成多个 PR。大改动在描述中说明拆分方式；不可拆分时，
  写明依赖关系和验证范围。行数用于提醒评审成本，不代替对改动完整性的判断。
- **必须**把纯格式化、重命名和逻辑改动分开，避免无关重排掩盖行为变化。
- **必须**在评审中区分“规范违规”和“个人偏好”；前者引用本文条目。
- 提交主题沿用仓库现有格式（如 `feat: ...`），一次提交只做一件事。

## 8. 例外流程

`NOLINT`、`#[allow]`、`cargo deny` 的 `ignore` 都是例外申请。每条例外必须：

1. 范围最小：一行、一个函数、一个依赖，不能整文件或整 crate。
2. 理由具体：说明规则为什么不适用，以及替代保障是什么。
3. 可追踪：PR 描述列出新增例外，并安排定期清理。

无法满足以上任一条，不要提交；先改设计或拆小问题。

## 9. 合并检查单

- [ ] `scripts/check.ps1 -Full` 退出 0。
- [ ] 改过 C++ 或打包：`scripts/build.ps1 -Full` 退出 0（含全量 clang-tidy）。
- [ ] 新增 `unsafe`：每块有具体 `SAFETY` 不变量，每个 `unsafe fn` 有 `# Safety` 调用契约。
- [ ] 新增 `NOLINT`/`#[allow]`：范围最小、理由具体、PR 已列明。
- [ ] 改 IPC/快照字段：路径与类型契约测试通过。
- [ ] 改 UI 文案：两份 locale 同步，`.resw` 已重新生成。
- [ ] 改设备协议：附实机结果与未覆盖状态。
- [ ] 新依赖：版本固定、许可证已审、`cargo-deny` 通过。
