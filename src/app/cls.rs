use super::*;

const FINISH: &str = "github.copilot.finishDeviceFlow";
const REJECT: &str = "github.copilot.didRejectNextEditSuggestionItem";
const IGNORE: &str = "github.copilot.didIgnoreNextEditSuggestionItem";

/// Keep notifications useful without forwarding log output, raw objects, or secrets.
pub(super) fn message(v: &Value) -> String {
    let text = v["message"].as_str().unwrap_or_default();
    let lower = text.to_ascii_lowercase();
    if [
        "bearer ",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "access_token",
        "authorization:",
        "token=",
    ]
    .iter()
    .any(|pat| lower.contains(pat))
    {
        return "服务端返回了敏感信息，已隐藏。请检查登录状态。".into();
    }
    short(&text.split_whitespace().collect::<Vec<_>>().join(" "), 300)
}

fn is_quota(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    [
        "quota",
        "429",
        "rate limit",
        "usage limit",
        "billing",
        "credits",
        "额度",
        "配额",
    ]
    .iter()
    .any(|word| s.contains(word))
}

impl App {
    // Winc refreshes its own dependency cache after a terminal install.
    // A running plugin receives no completion event and keeps its original PATH.
    pub(super) fn retry_install(&mut self) {
        self.cls.retry_at = None;
        self.cls.failed = false;
        if self.config.enabled() {
            self.start(false);
        }
    }

    pub(super) fn start(&mut self, explicit: bool) {
        if self.cls.process.is_some() || (self.cls.failed && !explicit) {
            return;
        }
        self.generation += 1;
        let process = match Server::start(
            &self.config,
            self.npm_prefix.as_deref(),
            self.generation,
            self.tx.clone(),
        ) {
            Ok(process) => process,
            Err(e) => {
                self.cls.failed = true;
                self.cls.retry_at = Some(Instant::now() + Duration::from_secs(3));
                if self.config.server.is_empty() && !self.prefix_requested {
                    self.prefix_requested = true;
                    crate::transport::query_prefix(self.tx.clone());
                }
                self.set_status("未连接", e);
                if explicit {
                    self.notify(e, true);
                }
                return;
            }
        };
        self.cls = Connection {
            process: Some(process),
            ..Default::default()
        };
        self.set_status("连接中", "正在初始化 GitHub Copilot Language Server");
        self.call("initialize",json!({
            "processId":std::process::id(),
            "clientInfo":{"name":"Winc","version":self.winc_version},
            "rootUri":self.folders.first().map(|f|&f["uri"]),
            "workspaceFolders":self.folders,
            "capabilities":{
                "workspace":{"workspaceFolders":true},
                "general":{"positionEncodings":["utf-16"]}
            },
            "initializationOptions":{
                "editorInfo":{"name":"Winc","version":self.winc_version},
                "editorPluginInfo":{"name":"Copilot Suggestions","version":env!("CARGO_PKG_VERSION")}
            }
        }),Call::Initialize);
    }

    pub(super) fn stop(&mut self) {
        self.invalidate();
        self.unsync_all();
        let host = std::mem::take(&mut self.host);
        for (id, p) in host {
            if let HostCall::Message { id, .. } = p.kind {
                self.reply(id, Value::Null);
            }
            self.tell("$/cancelRequest", json!({"id":id}));
        }
        let conn = std::mem::take(&mut self.cls);
        if let Some(server) = conn.process {
            server.stop(conn.initialized);
        }
        self.after_accept = None;
        self.dirty = None;
    }

    pub(super) fn disconnected(&mut self, detail: &str) {
        self.stop();
        self.cls.failed = true;
        self.set_status("未连接", detail);
    }

    fn initialized(&mut self, result: &Value) {
        let caps = &result["capabilities"];
        let sync = &caps["textDocumentSync"];
        let inline = &caps["inlineCompletionProvider"];
        let commands = &caps["executeCommandProvider"]["commands"];
        let supports = |name: &str| {
            commands
                .as_array()
                .is_some_and(|list| list.iter().any(|c| c == name))
        };
        // CLS advertises NES through its acceptance command, not an LSP
        // version number. We send incremental edits and use UTF-16 positions.
        if !(sync == 2 || (sync["change"] == 2 && sync["openClose"] != false))
            || !(inline == true || inline.is_object())
            || !supports("github.copilot.didAcceptNextEditSuggestionItem")
            || !supports(FINISH)
            || caps["positionEncoding"]
                .as_str()
                .is_some_and(|s| s != "utf-16")
        {
            self.disconnected(
                "CLS 缺少增量同步、UTF-16、行内补全、NES 或设备登录能力，请检查 serverPath",
            );
            return;
        }
        self.cls.version = result["serverInfo"]["version"]
            .as_str()
            .unwrap_or("未知版本")
            .to_owned();
        if let Some(commands) = caps["executeCommandProvider"]["commands"].as_array() {
            self.cls.commands = commands
                .iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect();
        }
        self.cls.initialized = true;
        self.lsp("initialized", json!({}));
        self.lsp("workspace/didChangeConfiguration", json!({"settings":{}}));
        self.set_status("已连接", "等待 Copilot 报告账户状态");
        if self.cls.login_requested {
            self.sign_in();
        }
    }

    pub(super) fn sign_in(&mut self) {
        self.start(true);
        if self.cls.process.is_none() {
            return;
        }
        if !self.cls.initialized {
            self.cls.login_requested = true;
            return;
        }
        self.cls.login_requested = false;
        if self.cls.authorized {
            self.notify("当前已登录。如需切换账户，请先退出。", false);
            return;
        }
        if self
            .cls
            .pending
            .values()
            .any(|p| matches!(p.kind, Call::SignIn | Call::Finish | Call::SignOut))
        {
            self.notify("已有账户操作正在进行", false);
            return;
        }
        self.call("signIn", json!({}), Call::SignIn);
        self.set_status("登录中", "正在向 GitHub 请求设备验证码");
    }

    fn login_code(&mut self, result: &Value) {
        let cmd = &result["command"];
        let code = result["userCode"].as_str().unwrap_or_default();
        if cmd["command"] != FINISH
            || !cmd["arguments"].is_array()
            || code.is_empty()
            || code.len() > 64
            || !code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            if !self.cls.authorized {
                self.set_status("检查登录", "没有收到设备验证码，请检查账户状态或重新连接");
                self.notify("未收到有效的 GitHub 设备验证码", true);
            }
            return;
        }
        self.set_status("等待确认", "请记下验证码后确认是否继续官方登录");
        self.ask("winc/showPick",json!({
            "title":"GitHub Copilot 登录",
            "placeholder":format!("请先记下设备验证码  {code}"),
            "items":[
                {"label":format!("验证码  {code}  ·  记下后继续"),"detail":"允许官方语言服务器打开浏览器，在 GitHub 完成授权"},
                {"label":"取消登录"}
            ],"selected":1
        }),HostCall::Login(cmd.clone()));
    }

    pub(super) fn finish_login(&mut self, cmd: Value) {
        if self.cls.initialized && cmd["command"] == FINISH {
            self.set_status("等待授权", "请在浏览器完成 GitHub 官方设备授权");
            self.call(
                "workspace/executeCommand",
                json!({"command":FINISH,"arguments":cmd["arguments"]}),
                Call::Finish,
            );
        }
    }

    pub(super) fn sign_out(&mut self) {
        if !self.cls.initialized || self.cls.signing_out {
            return;
        }
        self.invalidate();
        self.unsync_all();
        self.cls.authorized = false;
        self.cls.signing_out = true;
        self.set_status("正在退出", "正在退出官方语言服务器的 GitHub 账户");
        self.call("signOut", json!({}), Call::SignOut);
    }

    pub(super) fn temporary(&mut self, text: &str, alert: bool) {
        self.invalidate();
        let quota = is_quota(text);
        let title = if quota {
            "额度或频率受限"
        } else {
            "请求暂缓"
        };
        let detail = if text.is_empty() {
            "服务暂不可用，请检查网络和订阅状态"
        } else {
            text
        };
        self.cls.cooldown =
            Some(Instant::now() + Duration::from_secs(if quota { 300 } else { 30 }));
        self.set_status(title, detail);
        if alert {
            self.notify(detail, true);
        }
    }

    fn status_changed(&mut self, p: &Value) {
        if !self.cls.initialized || self.cls.signing_out {
            return;
        }
        let text = message(p);
        match p["kind"].as_str() {
            Some("Normal") => {
                let first = !self.cls.authorized;
                self.cls.authorized = true;
                self.cls.inactive = false;
                if first {
                    self.sync_all();
                }
                if !self.cooling() {
                    let title = if p["busy"] == true {
                        "生成中"
                    } else if !self.config.enabled() {
                        "已关闭"
                    } else {
                        "就绪"
                    };
                    self.set_status(
                        title,
                        if text.is_empty() {
                            "已登录 GitHub Copilot"
                        } else {
                            &text
                        },
                    );
                }
            }
            Some("Inactive") => {
                self.cls.inactive = true;
                self.invalidate();
                self.set_status("当前文件不可用", &text);
            }
            Some("Error") => {
                self.invalidate();
                self.unsync_all();
                self.cls.authorized = false;
                let lower = text.to_ascii_lowercase();
                let label = if is_quota(&text) {
                    self.cls.cooldown = Some(Instant::now() + Duration::from_secs(300));
                    "额度或频率受限"
                } else if lower.contains("not signed")
                    || lower.contains("sign in")
                    || lower.contains("not logged")
                    || lower.contains("not authenticated")
                {
                    "未登录"
                } else {
                    "服务拒绝"
                };
                self.set_status(
                    label,
                    if text.is_empty() {
                        "请检查 GitHub 登录与 Copilot 订阅"
                    } else {
                        &text
                    },
                );
            }
            Some("Warning") => {
                self.temporary(&text, false);
            }
            _ => (),
        }
    }

    pub(super) fn cooling(&self) -> bool {
        self.cls
            .cooldown
            .is_some_and(|until| until > Instant::now())
    }

    fn reply(&mut self, id: Value, result: Value) {
        self.send(json!({"jsonrpc":"2.0","id":id,"result":result}));
    }

    pub(super) fn message_choice(&mut self, id: Value, action: Option<&Value>) {
        self.reply(id, action.cloned().unwrap_or(Value::Null));
    }

    fn server_request(&mut self, id: Value, method: &str, p: &Value) {
        let result = match method {
            "workspace/workspaceFolders" => Value::Array(self.folders.clone()),
            "workspace/configuration" => {
                Value::Array(vec![Value::Null; p["items"].as_array().map_or(0, Vec::len)])
            }
            "window/workDoneProgress/create" => Value::Null,
            "window/showDocument" => json!({"success":false}),
            "window/showMessageRequest" => {
                let msg = message(p);
                let actions = p["actions"].as_array().cloned().unwrap_or_default();
                self.notify(&msg, p["type"] == 1);
                if is_quota(&msg) {
                    self.temporary(&msg, false);
                }
                if actions.is_empty() {
                    Value::Null
                } else {
                    let mut items = vec![json!({"label":"关闭","detail":short(&msg,190)})];
                    for action in actions.iter().take(40) {
                        items.push(
                            json!({"label":short(action["title"].as_str().unwrap_or("继续"),190)}),
                        );
                    }
                    self.ask(
                        "winc/showPick",
                        json!({
                            "title":"GitHub Copilot","placeholder":short(&msg,190),"items":items
                        }),
                        HostCall::Message { id, actions },
                    );
                    return;
                }
            }
            _ => {
                self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported"}}));
                return;
            }
        };
        self.reply(id, result);
    }

    pub(super) fn server_event(&mut self, v: Value) {
        if let Some(method) = v["method"].as_str() {
            let p = &v["params"];
            if let Some(id) = v.get("id") {
                self.server_request(id.clone(), method, p);
                return;
            }
            match method {
                "didChangeStatus" => self.status_changed(p),
                "window/showMessage" => {
                    let msg = message(p);
                    if is_quota(&msg) {
                        self.temporary(&msg, false);
                    }
                    self.notify(&msg, p["type"] == 1);
                }
                "$/cancelRequest" => {
                    if let Some(id) = self.host.iter().find_map(|(k, v)| match &v.kind {
                        HostCall::Message { id, .. } if *id == p["id"] => Some(*k),
                        _ => None,
                    }) {
                        self.host.remove(&id);
                        self.tell("$/cancelRequest", json!({"id":id}));
                        self.reply(p["id"].clone(), Value::Null);
                    }
                }
                _ => (), // No diagnostic publishing or forwarding CLS logs.
            }
            return;
        }
        let Some(id) = v["id"].as_u64() else {
            return;
        };
        let result = &v["result"];
        let Some(pending) = self.cls.pending.remove(&id) else {
            if let Some(idx) = self.cls.cancelled.iter().position(|(k, _)| *k == id)
                && let Some((_, api)) = self.cls.cancelled.remove(idx)
            {
                self.ignore_result(api, result);
            }
            return;
        };
        if !v["error"].is_null() {
            let error = &v["error"];
            let msg = message(error);
            let code = error["code"].as_i64().unwrap_or_default();
            match pending.kind {
                Call::Initialize => self.disconnected(&format!("初始化失败 ({code}) {msg}")),
                Call::Predict(_) if matches!(code, -32802..=-32800) => (),
                Call::Predict(_) if code == -32601 => {
                    self.disconnected(
                        "当前 CLS 不支持所请求的建议方法，请检查 serverPath 或手动更新官方 CLS",
                    );
                }
                Call::Predict(q) => {
                    self.temporary(&format!("Copilot ({code}) {msg}"), q.trigger.manual())
                }
                Call::Feedback => (),
                _ => {
                    self.cls.signing_out = false;
                    self.set_status("账户操作失败", &msg);
                    self.notify(&format!("账户操作失败 ({code}) {msg}"), true);
                }
            }
            return;
        }
        match pending.kind {
            Call::Initialize => self.initialized(result),
            Call::SignIn => self.login_code(result),
            Call::SignOut => {
                self.cls.signing_out = false;
                self.set_status("未登录", "已退出 GitHub Copilot");
                self.notify("已退出 GitHub Copilot", false);
            }
            Call::Finish => {
                if !self.cls.authorized {
                    self.set_status("等待状态", "已完成设备授权流程，正在等待 Copilot 确认");
                }
            }
            Call::Predict(q) => self.prediction(id, q, result),
            Call::Feedback => (),
        }
    }

    pub(super) fn remember_cancel(&mut self, id: u64, api: Api) {
        if self.cls.cancelled.len() >= 32 {
            self.cls.cancelled.pop_front();
        }
        self.cls.cancelled.push_back((id, api));
    }

    pub(super) fn ignore_result(&mut self, api: Api, result: &Value) {
        match api {
            Api::Unified
                if matches!(result["suggestion"]["kind"].as_str(), Some("edit" | "jump")) =>
            {
                self.dismiss_item(&result["suggestion"]["items"][0], false)
            }
            Api::Edit => self.dismiss_item(&result["edits"][0], false),
            _ => (),
        }
    }

    fn dismiss_item(&mut self, item: &Value, explicit: bool) {
        let Some(id) = item["command"]["arguments"][0]
            .as_str()
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let command = if explicit { REJECT } else { IGNORE };
        if self.cls.initialized && self.cls.commands.iter().any(|s| s == command) {
            self.call(
                "workspace/executeCommand",
                json!({"command":command,"arguments":[id]}),
                Call::Feedback,
            );
        }
    }

    pub(super) fn dismissed(&mut self, s: &Suggestion, explicit: bool) {
        if s.kind() == Kind::Edit {
            self.dismiss_item(&s.item, explicit);
        }
    }

    pub(super) fn accepted(&mut self, s: &Suggestion) {
        let cmd = &s.item["command"];
        if matches!(
            cmd["command"].as_str(),
            Some(
                "github.copilot.didAcceptCompletionItem"
                    | "github.copilot.didAcceptNextEditSuggestionItem"
            )
        ) && cmd["arguments"].is_array()
            && self.cls.initialized
        {
            self.call(
                "workspace/executeCommand",
                json!({
                    "command":cmd["command"],"arguments":cmd["arguments"]
                }),
                Call::Feedback,
            );
        }
        if self
            .docs
            .get(&s.target)
            .is_some_and(|d| d.revision == s.revision)
        {
            self.after_accept = Some((s.target, s.revision));
        }
    }
}
