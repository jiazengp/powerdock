## 改动

说明具体问题和改动后的行为。

## 验证

- [ ] `./scripts/dev/check.ps1 -Full` 通过。
- [ ] 改过 C++ 或打包相关：`./scripts/build/build.ps1 -Full`（含 clang-tidy）通过。
- [ ] 新增 `unsafe`/`NOLINT` 均带有具体理由（见 `STYLE.md`）。
- [ ] 改动 IPC/快照字段时，Rust/WinUI 契约测试通过。
- [ ] 新增/升级依赖时，版本已锁定、许可证已审，`cargo-deny` 通过。
- [ ] 构建或打包改动已验证完整包。
- [ ] 涉及设备协议或 Windows 交互时，说明实机结果及未覆盖状态。
- [ ] 更新了受影响的说明、变更记录或第三方许可。
- [ ] 按 `REVIEW.md` 检查完整状态变化、资源生存期、并发和失败清理。
- [ ] 涉及后台、循环、缓存或 UI 性能时，按 `PERFORMANCE.md` 附场景、二进制哈希、数据和未覆盖项；预算调整附依据。
