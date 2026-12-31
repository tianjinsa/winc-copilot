use super::*;

impl App {
    pub(super) fn notify(&mut self, text: &str, error: bool) {
        if !text.trim().is_empty() {
            self.tell(
                "winc/notify",
                json!({"message":short(&format!("Copilot · {text}"),490),
                "level":if error {"error"} else {"info"}}),
            );
        }
    }

    pub(super) fn set_status(&mut self, status: &str, detail: &str) {
        if self.status == status && self.detail == detail {
            return;
        }
        self.status = status.to_owned();
        self.detail = detail.to_owned();
        self.tell(
            "winc/setStatus",
            json!({"id":"connection","text":format!("Copilot · {status}"),
            "tooltip":format!("{detail}\n点击查看连接信息、登录或退出")}),
        );
    }

    pub(super) fn account(&mut self) {
        self.start(false);
        let path = self
            .cls
            .process
            .as_ref()
            .map(|s| s.path.display().to_string())
            .unwrap_or_default();
        let enabled = |b| if b { "开" } else { "关" };
        let modes = format!(
            "行内补全 {}   ·   下一处编辑 {}",
            enabled(self.config.inline),
            enabled(self.config.nes)
        );
        self.ask(
            "winc/showPick",
            json!({
                "title":"账户与建议",
                "placeholder":short(&format!("{} · {}",self.status,self.detail),170),
                "items":[
                    {"label":format!("连接状态 · {}",self.status),"detail":short(&self.detail,190)},
                    {"label":"登录 GitHub Copilot…","detail":"使用官方设备授权流程"},
                    {"label":"退出 GitHub Copilot…","detail":"从语言服务器注销账户"},
                    {"label":"重新连接","detail":"关闭并重新启动语言服务器"},
                    {"label":format!("服务器 {}",self.cls.version),"detail":short(&path,190)},
                    {"label":"触发行内补全","detail":"Ctrl+Alt+I"},
                    {"label":"请求下一处编辑","detail":"Ctrl+Alt+N"},
                    {"label":modes,"detail":"在 Winc 设置 → 插件 → Copilot Suggestions 中更改"}
                ]
            }),
            HostCall::Account,
        );
    }

    fn account_choice(&mut self, index: usize) {
        match index {
            0 => self.notify(&format!("{} · {}", self.status, self.detail), false),
            1 => self.sign_in(),
            2 => {
                if !self.cls.initialized {
                    self.notify("尚未连接语言服务器", false);
                    return;
                }
                self.ask(
                    "winc/showPick",
                    json!({"title":"退出 GitHub Copilot",
                    "placeholder":"此操作可能影响共享同一官方登录的其他编辑器",
                    "items":[{"label":"取消"},{"label":"确认退出 GitHub Copilot"}]}),
                    HostCall::Logout,
                );
            }
            3 => {
                self.stop();
                self.start(true);
            }
            4 => {
                let path = self
                    .cls
                    .process
                    .as_ref()
                    .map(|s| s.path.display().to_string())
                    .unwrap_or_default();
                self.notify(
                    &format!(
                        "Winc {} · CLS {} · {path}",
                        self.winc_version, self.cls.version
                    ),
                    false,
                );
            }
            5 => self.action("complete"),
            6 => self.action("next"),
            7 => self.notify(
                "前往 Winc 设置 → 插件 → Copilot Suggestions → 设置，修改开关和过滤规则",
                false,
            ),
            _ => (),
        }
    }

    pub(super) fn action(&mut self, action: &str) {
        match action {
            "account" => self.account(),
            "complete" | "next" => {
                let inline = action == "complete";
                if (inline && !self.config.inline) || (!inline && !self.config.nes) {
                    self.notify("该功能已关闭，可在插件设置中启用", false);
                    return;
                }
                self.invalidate();
                self.dirty = None;
                self.snapshot(
                    self.active,
                    Some(if inline {
                        Trigger::ManualInline
                    } else {
                        Trigger::ManualEdit
                    }),
                );
            }
            _ => (),
        }
    }

    pub(super) fn host_result(&mut self, kind: HostCall, result: &Value) {
        let index = result["index"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok());
        match kind {
            HostCall::Snapshot(id, manual) => self.got_snapshot(id, manual, result),
            HostCall::Verify(s) => self.verified(s, result),
            HostCall::Account => {
                if let Some(i) = index {
                    self.account_choice(i);
                }
            }
            HostCall::Login(cmd) => {
                if index == Some(0) {
                    self.finish_login(cmd);
                } else if !self.cls.authorized {
                    self.set_status("未登录", "登录已取消，可点击此处重试");
                }
            }
            HostCall::Logout => {
                if index == Some(1) {
                    self.sign_out();
                }
            }
            HostCall::Message { id, actions } => {
                let choice = index
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| actions.get(n));
                self.message_choice(id, choice);
            }
        }
    }
}
