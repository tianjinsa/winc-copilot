# Copilot Suggestions 1.1.0

为 Winc 0.4.390+ 提供原生行内代码补全与下一处编辑建议（NES）。支持 Windows、macOS、Linux，每个平台均支持 x64 和 ARM64。

[中文使用说明](plugins/copilot-suggestions/README.zh-CN.md) · [English](plugins/copilot-suggestions/README.md) · [Releases](https://github.com/tianjinsa/winc-copilot/releases)

## 使用

插件自动查找 PATH 和 npm 全局目录中的 GitHub 官方 Copilot Language Server。可通过 `serverPath` 指定独立程序、npm 启动入口或 JS 文件，通过 `nodePath` 指定 Node.js。已有兼容服务器时直接复用。

若缺少 CLS，安装 Node.js LTS 和 npm，在 Winc「设置 → 插件 → Copilot Suggestions → 需要的程序」点击安装并确认。内置终端在插件目录运行 `npm install -g --omit=optional @github/copilot-language-server`，成功后自动重新检测。打开代码文件，点击 Copilot 状态栏并按 GitHub 官方设备授权流程登录。

输入后自动显示建议，Ctrl+Alt+I 请求行内补全，Ctrl+Alt+N 请求 NES。Tab 接受，Esc 取消。可分别控制两种建议，设置语言与文件后缀白黑名单。

## 开发与验证

使用 Rust 1.99.1、Node.js 24 和 Python 3.9+。在对应架构的主机上运行以下命令，按需将 `linux-x64` 换成 `windows-arm64`、`macos-x64` 等平台标识。Windows 使用 `python` 或 PowerShell 7 的 `./scripts/package.ps1 -Arch x64`。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/package.py linux-x64
```

本地调试时将编译出的程序放入 `plugins/copilot-suggestions/.winc-bin/`，在 Winc 加载该插件目录。GitHub Actions 在六个原生 runner 上构建，检查二进制架构、执行权限和 ZIP 内容，运行离线协议测试并生成 SHA-256。平台 ZIP 仅包含插件程序与许可证。发行时根据已验证的产物生成清单索引。

独立社区插件，采用 MIT 许可证。Winc SDK 许可见 LICENSE-WINC-SDK。
