# Copilot Suggestions 1.1.1

An independent community code plugin for Winc providing GitHub Copilot Inline Completions and Next Edit Suggestions (NES) through the editor's native suggestion API and the official GitHub Copilot Language Server (CLS).

## Requirements and setup

Winc 0.4.390 or later on Windows, macOS or Linux (x64 and ARM64 on each), network access and a GitHub account with Copilot access are required. Enable Copilot Suggestions in Winc and review its permissions. The platform ZIP contains the plugin executable and licenses only.

1. The plugin checks PATH for `copilot-language-server` and searches the global npm prefix. To use an existing standalone executable, npm launcher or `dist/language-server.js`, set `serverPath` to its absolute path. This also lets Winc detect a custom installation outside PATH. Compatibility is checked during the protocol handshake. The plugin never automatically replaces an installed server.
2. If CLS is missing, open **Settings → Plugins → Copilot Suggestions → Required programs**, choose **Install** and confirm. Install [Node.js LTS](https://nodejs.org/en/download) with npm first if necessary. Make both commands available on PATH. Set `nodePath` to a specific Node.js executable for JS servers. Standalone CLS binaries can run without npm.
3. Winc runs `npm install -g --omit=optional @github/copilot-language-server` (using `npm.cmd` on Windows) in the plugin directory. Its terminal shows the command, working directory, live output and exit status. Detection resumes automatically after installation, without restarting Winc.
4. Open a writable code file. Use the Copilot status item or toolbar button to sign in through GitHub's official device flow. If disconnected, check the configured paths and executable permissions, then select Reconnect.

## Usage

- Type and pause for automatic inline or edit suggestions (default 300 ms).
- Ctrl+Alt+I requests inline completion; Ctrl+Alt+N requests NES.
- Tab accepts a visible suggestion. For an offscreen or folded target, the first Tab navigates and the second accepts.
- Esc dismisses; Ctrl+Z (Cmd+Z on macOS) undoes the accepted edit in one step.
- Cross-file suggestions require an explicit click on a status link, only for already-open synchronized documents.

Native Winc rendering handles the suggestion, and no edit is applied before acceptance. The two providers can be enabled independently. Language IDs and filename suffixes have configurable allowlists/denylists. Denied entries take precedence. The default suffix denylist includes env and envrc, including dotfiles such as .env and .envrc, which can contain secrets. The default plugin settings are in Simplified Chinese.

## Privacy and permissions

### Local document exclusion

- Built-in protection always excludes dotenv variants, credential dotfiles, common private keys/certificates/key stores, credential-named configuration and scripts, sensitive directories, and common dependency directories. Ordinary source modules such as `secret_manager.rs` are not excluded by name alone.
- By default `respectGitignore` honors repository and nested `.gitignore` rules, including files already tracked by Git. It does not read global Git excludes. Disabling this setting does not weaken built-in protection or other filters.
- Add a `.copilot-suggestions-ignore` file in the repository root to exclude additional files using Gitignore syntax (e.g. `config/production/` or `src/**/internal_*.rs`). Outside Git, the workspace root or file directory is used. Negation in this file cannot override built-in protection or other filters.
- Rules are rechecked before sending and during idle checks (about one second). Newly excluded documents are closed, their local snapshots discarded, and pending suggestions canceled. A fresh snapshot is obtained when a document becomes allowed again. The status bar shows a protected file, and manual triggers respect the same policy. Both the editor path and resolved target are checked; unresolvable paths or unreadable rules are blocked.
- These rules govern the plugin's document synchronization and suggestion requests to the CLS. They do not recall data already sent, control the official CLS's independent filesystem access, or replace OS-level isolation or GitHub organization policies.


The plugin requests file access (including locally opened files outside the workspace), edit access for native suggestion acceptance, and process permissions for its executable and npm for prefix lookup and confirmed installation. It launches the official CLS as a child process. Only matching, open, local writable text documents up to 1 MiB are synchronized. The plugin passes their text, incremental changes, cursor, path, workspace roots, formatting options and suggestion feedback to the official CLS, which communicates with GitHub Copilot according to GitHub's service and organization policies. The plugin author receives no data. Up to 24 matching document snapshots are retained in memory; document text and tokens are not stored by the plugin. The official CLS handles authentication and credentials. Review your organization's rules and never enable the plugin on code you are not permitted to send to Copilot. Filters do not replace organization policies or OS-level isolation.

See [GitHub Copilot docs](https://docs.github.com/en/copilot) and the [official CLS protocol](https://github.com/github/copilot-language-server-release). For detailed setup and troubleshooting, see [中文说明](README.zh-CN.md).

This is an independent community integration, not an official GitHub or Winc plugin. MIT license; see LICENSE-WINC-SDK for the SDK license and LICENSE-THIRD-PARTY for the full notices of the Rust dependencies.
