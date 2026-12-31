# Copilot Suggestions 1.1.0

为 Winc 0.4.390+ 提供 GitHub Copilot 的行内代码补全与下一处编辑建议（NES）。支持 Windows、macOS、Linux，每个平台均支持 x64 和 ARM64。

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

独立社区插件，采用 MIT 许可证。Winc SDK 许可见 LICENSE-WINC-SDK，其他 Rust 依赖的完整版权与许可声明见 LICENSE-THIRD-PARTY。更新 Cargo.lock 后运行 python scripts/notices.py 同步许可声明；打包时自动校验。

## 发行与市场更新

在 GitHub Actions 中选择 **Publish release → Run workflow**，使用 main 分支并填写与 `plugin.json` 和 Cargo 一致的新版本号。工作流构建并验证六个平台、创建草稿发行、校验所有资产、提交清单中的下载地址与 SHA-256、推送版本标签，最后发布 Release。普通提交仍只构建，不自动发行。勾选 `dry_run` 可仅验证而不发布；填写 `build_run_id` 可复用成功且构建输入未变化的 CI 产物，无需再次编译。

市场注册和后续更新需要向 [Winc Registry](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.md#updates) 提交 PR。正式发行后，Actions 的 `registry-submission` Artifact 提供对应版本及提交 SHA 的 TOML。平台 ZIP 是市场使用的二进制包，不是单独可导入的完整插件；正式版请通过 Winc 市场或仓库 Git URL 安装。若发布中途失败，先检查草稿、远程分支及标签，不覆盖同版本发行。
