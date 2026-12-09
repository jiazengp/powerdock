# 贡献设备兼容性

可以提交实机结果，也可以新增设备适配。先检查有无可用的读取方式。

## 1. 确认设备和现有路径

记录品牌、完整型号、固件、Windows 内部版本号、PowerDock 版本和连接方式。USB、接收器和蓝牙分开测，无法确认的型号或固件写「未知」。

在 `powerdock.exe` 所在目录打开 PowerShell。自更新便携版用 `current` 里的程序。前 3 条可以直接运行，后 2 条需要 PowerDock 正在运行。

```powershell
.\powerdock.exe agent capabilities
.\powerdock.exe agent compatibility
.\powerdock.exe agent diagnose --bluetooth
.\powerdock.exe agent devices list --all
.\powerdock.exe agent providers list
```

`compatibility` 显示当前 HID 接口的 VID/PID、Usage、报告长度、描述符、实验开关和不匹配原因。分享时保留排查所需的 VID/PID、Usage 和报告长度，删去设备昵称、MAC、序列号、设备路径和可关联报告的设备 ID。

已登记的编译期匹配详情见可选的 `protocol_fingerprint`。其中 `row_id` 标识一条型号规则，`reason` 说明是否匹配或卡在 PID、Usage、接口号、报告长度等条件。是否通过集合检查和启用实验读取器，仍看 `assessments`。

`protocol_candidates` 提示相似描述符或取数方式待验证的有线接口。Unifying 的盘点提示见 HID++ 的 `receiver_inventory_candidate`。`compatibility` 只查接口属性和描述符，后台读取资格见 `assessments`。

## 2. 选择最小接入方案

### 通过 Agent 添加本地适配

已有协议模板可以在运行时绑定本机尚未适配的接口。配置由正在运行的后台保存并立即应用，后续启动也会恢复。

```powershell
.\powerdock.exe agent protocols
.\powerdock.exe agent compatibility
.\powerdock.exe agent profiles list
.\powerdock.exe agent profiles add --interface-id HID_INTERFACE_ID --name "My mouse" --dry-run
.\powerdock.exe agent profiles add --interface-id HID_INTERFACE_ID --name "My mouse"
```

从 `compatibility` 选择确切的 `interface_id`，查看它的 `local_templates`。只有一个候选时可省略模板参数。有多个候选时，根据协议资料明确指定 `--template TEMPLATE_ID`，先带 `--dry-run` 检查生成的配置。描述符相似只表示模板候选。创建本地配置后，还需核对实际读数，模板缺失时需要增加协议实现。

添加成功返回配置 `profile.id`、监测 `target_id` 和 `refresh_pending`。后台会重新发现并按现有配额监测，可用 `agent devices catalog` 和 `agent devices list --all` 查看结果，需要时用 `agent devices refresh --id TARGET_ID` 请求刷新。若 `reader_enabled` 为 false，可在确认后用 `agent providers reader --reader local-hid --enabled true` 恢复该读取器。

```powershell
.\powerdock.exe agent profiles set --id PROFILE_ID --enabled false
.\powerdock.exe agent profiles set --id PROFILE_ID --enabled true
.\powerdock.exe agent profiles remove --id PROFILE_ID
```

用 `profiles add --id PROFILE_ID` 可以原子替换已有配置。保存失败时保留旧配置与会话。更新、关闭或删除会撤销受影响的旧读取，其他配置继续运行。预览模式只允许读取配置，拒绝添加和修改。

本地配置绑定接口的脱敏 ID、VID/PID、Usage、报告长度和容器指纹，最多 16 条。同一个外设容器只允许一个本地配置。端口或接口变化后，重新核对元数据并用原配置 ID 更新。已有内置适配的接口继续使用原 reader/profile 开关。本地适配与现有设备共同使用 16 个活跃名额和 4 路 I/O，超额条目显示为 `budget_deferred`。

配置只引用已编译模板，不能定义原始请求、脚本或 DLL。新映射保持实机状态 `not_checked`，充电状态未知。降级到不支持本地配置的版本前，删除本地配置并恢复 `local-hid` 读取器的默认启用状态。

| 已有证据 | 优先做法 |
| --- | --- |
| Windows、标准 BLE 或标准 HID 已提供电量 | 先试现有读取方式，再按实际问题修发现、匹配或解析。 |
| 同系列设备共用协议 | 用公开规范或实机报文核对请求、回复和适用范围，再复用读取代码。 |
| 新品牌或不同协议 | 记录规范、上游版本、许可、Windows 读取方式和已知副作用。证据不足时先提交调查结果。 |
| 新设备类型或电池组件 | 沿用数据模型，说明设备类别、连接方式、电量精度和电池用途。 |

按型号、连接方式、接口能力及 VID/PID 或已验证的协议身份，限定适配范围。只发送经过验证的只读查询。复用代码或资料时核对许可，并更新 [第三方许可](THIRD_PARTY_NOTICES.md)。

## 3. 接入现有代码

- 在 [`src/adapters/`](src/adapters/) 维护协议和设备匹配。设备发现和 `agent compatibility` 共用这些规则。
- Windows HID 状态查询复用 [`device.rs`](src/adapters/device.rs) 的句柄和 [`Reply`](src/adapters/device/overlapped.rs)。先开始读取，再发送查询。提交、等待和完成都用同一截止时间并检查会话。
- 复用 [`discovery.rs`](src/monitor/discovery.rs) 和 [`reader.rs`](src/monitor/reader.rs) 的发现、去重、会话和调度。保留超时、取消、同接收器串行查询和标准来源回退。
- 按协议校验回复关联、长度、报告 ID、校验和、数值范围。用 [`battery.rs`](src/battery.rs) 表达实报百分比、粗档、估算、缓存和未知值。
- 实验开关沿用 [`providers.rs`](src/settings/providers.rs)。适用范围要精确，尚待实测的专用读取方式默认关闭。

## 4. 验证并提交结果

1. 测试匹配与解析，覆盖相近但不匹配的接口、截断或错误回复、掉线和取消后的迟到回复。注明数据来自实机还是模拟。
2. 运行 `pwsh -NoProfile -File scripts/dev/check.ps1`。按改动范围补跑 Release 构建、界面或 Agent CLI 检查。
3. 在实机上和厂商软件等独立来源对照电量，记录来源、精度和条件。检查充电、重连、唤醒、切换连接方式及厂商软件同时运行。未覆盖的情况标为「待测」。
4. 在 PR 写明已测和待测项，附上命令、版本、退出码和去掉设备标识的结果。实机读到有效电量后，再标为已支持。

只提交反馈时，提供设备信息、操作步骤、预期和实际结果，以及去掉设备标识的输出。提交代码时再补协议来源和受影响的型号。

### 定点实机验收

以下定点测试需要对应硬件。默认的 `cargo test` 会跳过它们。

```powershell
cargo test --locked hardware_passive_status_first_report -- --ignored --nocapture
cargo test --locked hardware_rapoo_vt9_air_control_report -- --ignored --nocapture
cargo test --locked hardware_x23_pro_rf_feature_trigger -- --ignored --nocapture
cargo test --locked hardware_x23_pro_usb_report_declarations -- --ignored --nocapture
cargo test --locked hardware_x23_pro_usb_first_report -- --ignored --nocapture
cargo test --locked hardware_unifying_pairing_and_unit_evidence -- --ignored --nocapture
cargo test --locked hardware_unifying_sleep_and_wake -- --ignored --nocapture
cargo test --locked hardware_unifying_worker_observations -- --ignored --nocapture
```

- 无线首包测试适用于雷柏 VT9 Pro 1K 或前行者 X23 Pro 远大芯版接收器，记录首个有效电量和耗时。
- 雷柏 VT9 Air 只接受 `24AE:4400 / FF00:000E` 的 32 字节收发集合。默认 `write32`。通过 `POWERDOCK_VT9_AIR_TRIAL` 可单次选择 `write33`、`set32` 或 `set33`。四种测试都用 32 字节输入缓冲区。输出区分发送前后相同、变化和缺少基线，并保留原始电量字节供厂商软件对照。
- X23 Pro 无线跨集合测试需要同一个 `04F3:026F` 的 32 字节 Input 集合和最大缓冲区为 136 字节的 Feature-only 集合，各自声明 `0x04` 和 `0x05`。监听就绪后等待六秒。收到被动包时继续测下一次心跳，用间隔约束查询窗口。没有被动包时仍可做一次只读 Feature GET。查询和等待共用 800 毫秒，只计提交完成后观察到的电量包。重复实机试验，比较被动间隔与查询后的结果。
- X23 Pro 有线先收集 `04F3:026E` 的描述符，再测 `0x04` 状态推送。设置 `POWERDOCK_X23_USB_FEATURE=1` 时，同一集合还须声明 `0x05` 且最大 Feature 缓冲区为 136 字节。测试挂接监听后读一次 Feature，并记录最早接受的有效推送。是否由这次 GET 触发仍需与被动结果对照。
- Unifying 使用一只 `046D:C52B` 和两个唤醒的 HID++ 2.x 外设，外设须支持 `0x0003` v1 或更新版本的 Unit ID，并能返回准确的电量百分比。盘点尝试检查最多六个槽，总预算六秒，每槽预算一秒。输出区分空槽、忙、已配对但暂时不可达、证据不确定和未检查。空槽需要接收器明确返回对应槽号的 `0x08`。槽 1、2 需要分别取得可验证的读数。设置 `POWERDOCK_UNIFYING_REPLACEMENT=1` 可在同一次测试中取两份快照。在提示后通过厂商工具更换槽 1 的同型号外设，保持槽 2，唤醒两台设备后按 Enter。测试在内存中核对两个身份以及阈值、提醒和显示类型的归属。
- `hardware_unifying_sleep_and_wake` 单独验证槽 1 暂时不可达时仍保留配对、槽 2 还能读电量，以及唤醒后两槽身份一致。按终端提示让槽 1 在五分钟内进入睡眠或关机，记录采用的方式，再唤醒两台设备。休眠步骤需要接收器返回 `0x09` 不可达。若接收器正忙，等设备通信稳定后重试。身份原值只用于内存比较。
- `hardware_unifying_worker_observations` 将已核实的两个槽位交给独立的监测测试实例，使用正式 Worker、读取器和 I/O 配额取得各自的实时电量。每次查询重新核对配对表与 Unit，身份不一致时结束这条读取。对照每个实体设备的厂商电量，并记录初始读数与 Worker 读数。测试结果只在内存中传递。
