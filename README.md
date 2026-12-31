# Copilot Suggestions

GitHub Copilot 行内代码补全与下一处编辑建议（NES），适用于 Winc 0.4.390+（Windows x64 / ARM64）。

[中文使用说明](plugins/copilot-suggestions/README.zh-CN.md) · [English](plugins/copilot-suggestions/README.md) · [Releases](https://github.com/tianjinsa/winc-copilot/releases)

## 开发、测试与构建

Rust 1.99.1、Node.js 20.8+（推荐 LTS）和 Windows MSVC 工具链。项目使用锁定版本的官方 Copilot Language Server 和 Winc Rust SDK。

```powershell
.\scripts\install-server.ps1
.\scripts\test.ps1
.\scripts\package.ps1 -Arch x64
```

`package.ps1` 生成针对 Winc 的二进制 ZIP，包含插件程序与锁定的官方 CLS JS 依赖。ARM64 在对应的 Windows ARM64 runner 上使用 `-Arch arm64`。本机程序和 npm 依赖从相对路径发现，仓库不包含用户账号、个人配置、凭据、本机绝对路径或构建缓存。

`tests/integration.mjs`、`tests/preview.mjs` 使用离线模拟服务验证建议协议，`test.ps1 -WincHost` 可用独立 Winc 测试宿主验证编辑行为。可选 `-OfficialSmoke` 仅验证隔离的官方 CLS 初始化，不登录、不发送代码或真实建议请求。

## 发行

GitHub Actions 在 Windows x64 与 ARM64 上分别测试、构建并上传二进制 ZIP 和校验文件。发行前必须验证两个架构的构建结果与 SHA-256，在清单的 `main.binaries` 记录发行地址、大小及校验值，并将最终源码与对应发行版关联。Winc 安装时从 GitHub 自动下载本机对应架构的 ZIP 并校验。

许可证：MIT。第三方软件遵循各自许可，参见 LICENSE-WINC-SDK 及依赖附带的许可证。

本项目为独立社区插件，与 GitHub、Winc 无官方隶属关系。
