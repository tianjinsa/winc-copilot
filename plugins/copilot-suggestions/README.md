# Copilot Suggestions

An independent community code plugin for Winc providing GitHub Copilot Inline Completions and Next Edit Suggestions (NES) through the editor's native suggestion API and the official GitHub Copilot Language Server (CLS).

**Requirements:** Winc 0.4.390 or later; Windows x64 or ARM64; Node.js 20.8+ (an LTS version is recommended); network access and an eligible GitHub Copilot account. An existing standalone official CLS executable can be selected instead of Node.js.

## Installation

Enable plugins in Winc. Install Copilot Suggestions from the plugin marketplace when listed, or use Add Plugin → Git URL with <https://github.com/tianjinsa/winc-copilot>. Winc selects and verifies the Windows binary archive for your architecture. Enable the plugin and review its permissions. The binary archive includes the pinned official CLS JavaScript dependencies, but not Node.js.

Open a writable code file. Use the Copilot status item or toolbar button to sign in using GitHub's device authorization flow. The plugin does not require a personal access token. Configure serverPath or nodePath to use existing trusted installations.

## Usage

- Type and pause for automatic inline or edit suggestions (default 300 ms).
- Ctrl+Alt+I requests inline completion; Ctrl+Alt+N requests NES.
- Tab accepts a visible suggestion. For an offscreen or folded target, the first Tab navigates and the second accepts.
- Esc dismisses; Ctrl+Z undoes the accepted edit in one step.
- Cross-file suggestions require an explicit click on a status link, only for already-open synchronized documents.

Native Winc rendering handles the suggestion, and no edit is applied before acceptance. The two providers can be enabled independently. Language IDs and filename suffixes have configurable allowlists/denylists. Denied entries take precedence. The default plugin settings are in Simplified Chinese.

## Privacy and permissions

The plugin requests file access (including locally opened files outside the workspace), edit access for native suggestion acceptance, and process permission for its executable. It launches the official CLS as a child process. Only matching, open, local writable text documents up to 1 MiB are synchronized. The plugin passes their text, incremental changes, cursor, path, workspace roots, formatting options and suggestion feedback to the official CLS, which communicates with GitHub Copilot according to GitHub's service and organization policies. The plugin author receives no data. Up to 24 matching document snapshots are retained in memory; document text and tokens are not stored by the plugin. The official CLS handles authentication and credentials. Review your organization's rules and never enable the plugin on code you are not permitted to send to Copilot. Filters do not replace organization policies or OS-level isolation.

See [GitHub Copilot docs](https://docs.github.com/en/copilot) and the [official CLS protocol](https://github.com/github/copilot-language-server-release). For detailed setup and troubleshooting, see [中文说明](README.zh-CN.md).

This is an independent community integration, not an official GitHub or Winc plugin. MIT license; the Winc SDK and included upstream dependencies retain their own notices.
