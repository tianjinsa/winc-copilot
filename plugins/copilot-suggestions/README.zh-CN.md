# Copilot Suggestions 1.1.1

为 Winc 提供 GitHub Copilot 行内代码补全（Inline Completions）与下一处编辑建议（Next Edit Suggestions，NES）的社区代码插件。使用 Winc 的原生建议与编辑接口，采用 GitHub 官方 Copilot Language Server（CLS），无需配置第三方代理或 API 密钥。

## 使用条件

- Winc 0.4.390 或更高版本。Windows、macOS 和 Linux 均支持 x64 与 ARM64。
- 可访问 GitHub Copilot 服务的网络及有权使用 Copilot 的 GitHub 账号。
- 官方独立 CLS 可直接运行。npm 安装方式需要 Node.js 和 npm，推荐 [Node.js LTS](https://nodejs.org/en/download)。

## 安装与登录

1. 在 Winc 中启用 Copilot Suggestions，阅读并确认权限。平台 ZIP 只包含插件程序和许可证，不能单独作为完整插件导入。
2. 已安装官方 CLS 时，插件会查找 PATH 中的 `copilot-language-server`、npm 启动入口和全局安装目录。可将 `serverPath` 设为可信独立可执行文件、npm 入口或 `dist/language-server.js` 的绝对路径。自定义 npm 目录不在 Winc 的 PATH 中时，直接指定路径即可让 Winc 识别。插件按协议能力检查兼容性，不会自动更改已安装版本。
3. 缺少 CLS 时，打开「设置 → 插件 → Copilot Suggestions → 需要的程序」，点击安装并确认。Winc 内置终端在插件目录运行 `npm install -g --omit=optional @github/copilot-language-server`（Windows 使用 `npm.cmd`），显示工作目录、命令、实时输出和退出状态。缺少 npm 时先安装 Node.js LTS，并确保 Winc 能从 PATH 找到 node 和 npm。
4. 安装成功后自动重新检测，无需重启 Winc。打开匹配的本地代码文件，点击状态栏 Copilot 或标签栏按钮，选择登录，记下设备验证码并在 GitHub 官方页面授权。若仍未连接，请检查文件执行权限、`nodePath` 和 `serverPath`，再选择「重新连接」。

## 功能与快捷键

| 操作 | 默认按键或入口 |
| --- | --- |
| 自动建议 | 输入后停顿，默认 300 毫秒 |
| 手动请求行内补全 | Ctrl+Alt+I |
| 手动请求下一处编辑 | Ctrl+Alt+N |
| 接受当前灰字或编辑建议 | Tab |
| 目标在视野外或折叠区 | 第一次 Tab 展开并定位，第二次 Tab 接受 |
| 拒绝当前建议 | Esc |
| 撤销一次接受的全部修改 | Ctrl+Z，macOS 使用 Cmd+Z |

普通补全在光标处显示灰字；NES 在要修改的代码处显示原生增删差异，可插入、替换、删除或修改多行。原文在确认之前不变，接受由 Winc 完成，遵循编辑器的配色、滚动、定位和撤销机制。Tab、Esc 由编辑器上下文分配，不截获全局键盘。

跨文件建议只针对已打开、已同步且版本一致的文件。状态栏显示目标文件时，点击后定位并展示原生差异，再按 Tab 确认；不自动切换文件，也不主动打开未同步的文件。

## 设置

在「设置 → 插件 → Copilot Suggestions」中调整。

| 设置 | 默认值与作用 |
| --- | --- |
| inline / nes | 两类建议独立开启或关闭 |
| debounceMs | 300；输入停顿 100–2000 ms，单独移动光标至少等待 500 ms |
| languageAllow | 常见编程语言 ID；留空不限制 |
| languageDeny | 默认 dotenv |
| extensionAllow | 后缀白名单，留空不限制 |
| extensionDeny | 默认 env, envrc, pem, key, p12, pfx, min.js, min.css |
| respectGitignore | 默认开启；匹配仓库及嵌套 `.gitignore` 的路径不参与建议 |
| serverPath | 可选：官方 CLS 的绝对路径 |
| nodePath | 可选：Node.js 绝对路径 |
| tabSize / insertSpaces | 缩进参数，默认 4 / 空格 |

白黑名单使用逗号、分号或空白分隔，忽略大小写。任何黑名单匹配即排除，非空白名单必须同时满足；后缀支持 d.ts 等完整点分后缀，不使用通配符。两种建议及手动触发均遵守过滤规则。

仅同步匹配规则、带绝对本地路径的可写文本文件（不超过 1 MiB）。跳过无路径、远程、UNC、被隐私规则排除及包含 NUL 的文件。多光标与非空选区暂停建议。Vim 插入/替换模式正常支持，两次 Tab 的定位与接受遵循原生行为。

## 数据、权限与隐私

启用插件前，请确认你有权将打开的项目代码交给 GitHub Copilot 处理。

### 本地敏感路径与项目忽略

- 内置保护始终生效，包括 `.env`、`.env.*`、`.envrc`、`.npmrc`、`.netrc`、`.pypirc`、常见私钥/证书/密钥库、凭据相关配置和脚本，以及 `.git`、`.ssh`、`.aws`、`.gnupg` 和常见依赖目录。通过配置文件名识别敏感项时不屏蔽普通的 `secret_manager.rs` 等源码。
- 默认复用所在 Git 仓库的 `.gitignore`（包括各级嵌套文件），让项目现有排除规则同时限制插件同步。按路径匹配，即使文件已被 Git 跟踪也会排除；关闭 `respectGitignore` 只关闭这一层。此功能不读取 Git 全局排除文件。
- 如需排除必须提交到 Git 但不应参与补全的文件，在项目根目录新增 `.copilot-suggestions-ignore`，语法与 Gitignore 一致，例如：

  ```gitignore
  config/production/
  src/**/internal_*.rs
  ```

  该文件的否定规则仅作用于自身规则，不能覆盖内置保护或其他过滤条件。无 Git 仓库则使用所属工作区或当前文件目录。
- 插件在发送前重新评估路径，并在闲置检查（约 1 秒）时刷新规则；新排除的已同步文档会被关闭并释放本地快照，相关进行中建议会取消，恢复允许后重新读取当前文档。状态栏显示“已保护”，手动请求也不会绕过。已有符号链接路径和解析后的目标均参与检查；无法可靠读取规则或解析路径时不发送文档。
- 这些规则约束插件自身交给 CLS 的文档同步和建议请求，不会撤回此前传输的数据，也不是 CLS 进程的文件系统隔离。请勿据此假设整个 CLS 或 GitHub 服务完全无法访问项目中的其他路径。需要严格保密的项目请按组织策略及操作系统权限隔离。


- **文件权限（all）**：通过 Winc 读取本地已打开、符合筛选规则的文档及版本，用于补全上下文；允许单独打开工作区之外的文件。插件不扫描整个磁盘。
- **编辑权限**：显示原生建议并由 Winc 在用户确认时应用。
- **进程权限**：启动本插件及其官方 CLS 子进程。JS 版使用本机 Node.js。npm 用于查询全局目录和执行用户确认的安装。
- **数据传输**：插件将符合过滤条件的打开文档文本、增量修改、光标、文件路径、项目根目录与附加目录、格式化参数，以及建议展示/接受/拒绝反馈交给官方 CLS；CLS 根据 GitHub Copilot 服务的规则处理并向 GitHub 发送所需信息。插件自身不调用第三方 AI 服务，也不向作者发送用户数据。
- **存储**：插件在内存中保留最多 24 份合规文档快照，退出时释放；不持久保存正文或令牌。GitHub 登录及凭据由官方 CLS 管理，遵循 GitHub 的账户、隐私和组织策略。过滤规则不能代替组织策略或系统级文件隔离。如需注销，使用插件账户菜单。

更多关于 GitHub Copilot 数据及服务规则的信息参见 [GitHub Copilot 官方文档](https://docs.github.com/en/copilot) 与 [CLS 官方协议](https://github.com/github/copilot-language-server-release)。

## 常见问题

- 未连接：确认 Node.js 在 PATH 中（或配置 nodePath），也可配置已有官方服务器，点击重新连接。
- 未登录或服务拒绝：检查 GitHub 授权、网络、订阅和组织规则。插件不读取浏览器凭据或自行使用 PAT。
- 没有建议：检查语言与后缀规则、只读状态、选区、光标和功能开关，服务也可能确实没有候选。迟到、错误版本或超限建议会被舍弃。
- 卸载：在 Winc 插件页禁用并移除；如需注销 Copilot 账号，请先通过账户菜单明确退出。

## 开源与许可

本插件为独立社区集成，不由 GitHub 或 Winc 官方发行。插件使用 MIT 许可证，Winc SDK 许可见 LICENSE-WINC-SDK，其他 Rust 依赖的完整版权与许可声明见 LICENSE-THIRD-PARTY。官方 CLS 单独安装，遵循其自身许可。GitHub Copilot 服务遵循 GitHub 自身条款。
