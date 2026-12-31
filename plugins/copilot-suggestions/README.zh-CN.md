# Copilot Suggestions

为 Winc 提供 GitHub Copilot 行内代码补全（Inline Completions）与下一处编辑建议（Next Edit Suggestions，NES）的社区代码插件。使用 Winc 的原生建议与编辑接口，采用 GitHub 官方 Copilot Language Server（CLS），无需配置第三方代理或 API 密钥。

## 使用条件

- Winc 0.4.390 或更高版本；Windows x64、ARM64。
- Node.js 20.8 或更高版本（推荐当前 LTS），用于运行发行包内的 CLS。也可以指定已有的官方独立语言服务器。
- 可访问 GitHub Copilot 服务的网络及有权使用 Copilot 的 GitHub 账号。订阅和组织策略由 GitHub 管理。

## 安装与登录

1. 在 Winc 设置中启用插件模块，打开「设置 → 插件 → 浏览」搜索 **Copilot Suggestions**。市场收录前，可通过「添加插件」使用本仓库的 HTTPS Git 地址：<https://github.com/tianjinsa/winc-copilot>。
2. Winc 按本机架构下载发行包并校验 SHA-256。启用插件，阅读并确认权限。发行包内含锁定版本的官方 CLS JS 依赖，不含 Node.js，也不会全局安装 npm 软件包。
3. 打开可写本地代码文件。点击状态栏 Copilot 或标签栏 Copilot Suggestions 按钮；选择登录，记下设备验证码，在 GitHub 官方页面完成授权。就绪后可直接编辑代码。

如果 Winc 无法找到 Node.js，在设置中指定 `nodePath`。如想复用已安装的官方 CLS，可设置 `serverPath` 指向其可执行文件或 `dist/language-server.js`，无需重新安装。发行版 ZIP 是供 Winc 下载的平台二进制包，本身并非完整插件清单；请使用上述 Git 地址或市场安装。

## 功能与快捷键

| 操作 | 默认按键或入口 |
| --- | --- |
| 自动建议 | 输入后停顿，默认 300 毫秒 |
| 手动请求行内补全 | Ctrl+Alt+I |
| 手动请求下一处编辑 | Ctrl+Alt+N |
| 接受当前灰字或编辑建议 | Tab |
| 目标在视野外或折叠区 | 第一次 Tab 展开并定位，第二次 Tab 接受 |
| 拒绝当前建议 | Esc |
| 撤销一次接受的全部修改 | Ctrl+Z |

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
| extensionDeny | 默认 env, pem, key, p12, pfx, min.js, min.css |
| serverPath | 可选：官方 CLS 的绝对路径 |
| nodePath | 可选：Node.js 绝对路径 |
| tabSize / insertSpaces | 缩进参数，默认 4 / 空格 |

白黑名单使用逗号、分号或空白分隔，忽略大小写。任何黑名单匹配即排除，非空白名单必须同时满足；后缀支持 d.ts 等完整点分后缀，不使用通配符。两种建议及手动触发均遵守过滤规则。

仅同步匹配规则、带绝对本地路径的可写文本文件（不超过 1 MiB）。跳过无路径、远程、UNC、.git 内及包含 NUL 的文件。多光标与非空选区暂停建议。Vim 插入/替换模式正常支持，两次 Tab 的定位与接受遵循原生行为。

## 数据、权限与隐私

启用插件前，请确认你有权将打开的项目代码交给 GitHub Copilot 处理。

- **文件权限（all）**：通过 Winc 读取本地已打开、符合筛选规则的文档及版本，用于补全上下文；允许单独打开工作区之外的文件。插件不扫描整个磁盘。
- **编辑权限**：显示原生建议并由 Winc 在用户确认时应用。
- **进程权限**：启动本插件及其官方 CLS 子进程。JS 版使用本机 Node.js。
- **数据传输**：插件将符合过滤条件的打开文档文本、增量修改、光标、文件路径、项目根目录与附加目录、格式化参数，以及建议展示/接受/拒绝反馈交给官方 CLS；CLS 根据 GitHub Copilot 服务的规则处理并向 GitHub 发送所需信息。插件自身不调用第三方 AI 服务，也不向作者发送用户数据。
- **存储**：插件在内存中保留最多 24 份合规文档快照，退出时释放；不持久保存正文或令牌。GitHub 登录及凭据由官方 CLS 管理，遵循 GitHub 的账户、隐私和组织策略。过滤规则不能代替组织策略或系统级文件隔离。如需注销，使用插件账户菜单。

更多关于 GitHub Copilot 数据及服务规则的信息参见 [GitHub Copilot 官方文档](https://docs.github.com/en/copilot) 与 [CLS 官方协议](https://github.com/github/copilot-language-server-release)。

## 常见问题

- 未连接：确认 Node.js 在 PATH 中（或配置 nodePath），也可配置已有官方服务器，点击重新连接。
- 未登录或服务拒绝：检查 GitHub 授权、网络、订阅和组织规则。插件不读取浏览器凭据或自行使用 PAT。
- 没有建议：检查语言与后缀规则、只读状态、选区、光标和功能开关，服务也可能确实没有候选。迟到、错误版本或超限建议会被舍弃。
- 卸载：在 Winc 插件页禁用并移除；如需注销 Copilot 账号，请先通过账户菜单明确退出。

## 开源与许可

本插件为独立社区集成，不由 GitHub 或 Winc 官方发行。插件使用 MIT 许可证，Winc SDK 许可见 LICENSE-WINC-SDK；发行包中保留官方 CLS 及 npm 依赖的许可证与声明。GitHub Copilot 服务遵循 GitHub 自身条款。
