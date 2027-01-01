# 1.2.0 验证范围

- 隐私覆盖：内置敏感文件、大小写和目录、Gitignore 嵌套与否定规则、独立项目忽略、规则无法读取时阻止同步、动态取消请求与关闭文档、恢复时获取新快照、链接目标过滤。Windows 目录联接经离线协议测试；普通文件符号链接测试在系统允许创建链接时执行。
- Rust 格式、Clippy、单元测试覆盖本地 URI、UTF-16、CRLF、白黑名单和原生建议范围。另验证 Shell 语言的 .envrc（包括大小写和不同平台路径）默认不匹配，离线集成测试验证打开、输入和手动触发均不向 CLS 发送其内容。
- `tests/discovery.mjs` 在临时目录模拟缺失依赖、全局安装、自动重连、PATH 入口及手动路径。
- `tests/integration.mjs` 与 `tests/preview.mjs` 离线验证补全、NES、拒绝、接受、跨文件定位、重连和配额退避。
- `scripts/test.ps1 -WincHost` 使用 Winc 测试宿主验证解码、Tab、Esc 与撤销。指定 `-WincSource` 选择本地 Winc 源码。
- `-OfficialSmoke` 在隔离目录握手，不登录或请求真实建议。可通过 `WINC_COPILOT_SERVER` 指定官方程序路径。
- 六平台构建校验 PE、Mach-O 或 ELF 文件头、ZIP 白名单、执行权限和 SHA-256。真实账户授权和在线建议需要在用户环境中验证。
