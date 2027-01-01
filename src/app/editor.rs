use super::*;

// Bound the total document snapshots, even after restoring a large workspace.
const MAX_OPEN: usize = 24;

impl App {
    pub(super) fn host_event(&mut self, v: Value) {
        // Recheck before document updates, responses, and manual actions.
        // Selection-only events can be frequent; actual prediction and
        // display each recheck, as does the idle timer.
        let Some(method) = v["method"].as_str() else {
            self.refresh_privacy(None);
            if let Some(id) = v["id"].as_u64()
                && let Some(p) = self.host.remove(&id)
            {
                self.host_result(p.kind, &v["result"]);
            }
            return;
        };
        if let Some(id) = v.get("id") {
            self.emit(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported"}}));
            return;
        }
        if matches!(
            method,
            "winc/documentChanged"
                | "winc/documentSaved"
                | "winc/action"
                | "winc/statusClicked"
                | "winc/ghostTextAccepted"
                | "winc/editSuggestionAccepted"
        ) {
            self.refresh_privacy(None);
        }
        let p = &v["params"];
        let doc = p["document"].as_u64();
        // Save As, a language switch, read-only mode or a newly redacted
        // path can be announced before Winc refreshes the document stream.
        // Never forward a change under the previous file's identity.
        if matches!(
            method,
            "winc/activeEditorChanged" | "winc/documentChanged" | "winc/documentSaved"
        ) && let Some(id) = doc
            && self.docs.get(&id).is_some_and(|d| {
                p.get("path").is_some_and(|path| path != &d.path)
                    || p.get("language").is_some_and(|lang| lang != &d.language)
                    || !p["remote"].is_null()
                    || p["readOnly"] == true
            })
        {
            self.forget(id);
            self.followed.remove(&id);
            self.protected.remove(&id);
            self.needs_snapshot.remove(&id);
            self.focus();
        }
        match method {
            "winc/initialize" => {
                if p["protocol"] != 1 {
                    self.notify("不兼容的 Winc 插件协议版本", true);
                    self.exit = true;
                    return;
                }
                self.winc_version = p["version"].as_str().unwrap_or("unknown").to_owned();
                self.root = p["workspace"].clone();
                self.extra = p["folders"].clone();
                self.folders = config::folders(&self.root, &self.extra);
                self.config = Config::read(&p["settings"]);
                self.tell("winc/watchSelection", json!({"enabled":true}));
                self.idle_status();
            }
            "winc/settingsChanged" => self.settings(&p["settings"]),
            "winc/workspaceChanged" | "winc/foldersChanged" => {
                self.invalidate();
                if method == "winc/workspaceChanged" {
                    self.root = p.clone();
                } else {
                    self.extra = p["folders"].clone();
                }
                self.workspace();
            }
            "winc/documentOpened" => self.open(p),
            "winc/documentChanged" => self.change(p),
            "winc/documentClosed" => {
                if let Some(id) = doc {
                    self.forget(id);
                    self.followed.remove(&id);
                    self.protected.remove(&id);
                    self.needs_snapshot.remove(&id);
                    self.refresh_privacy(None);
                    self.focus();
                }
            }
            "winc/activeEditorChanged" => self.activate(doc),
            "winc/selectionChanged" => {
                if let (Some(id), Some(rev)) = (doc, p["revision"].as_u64()) {
                    self.clear_advanced_ghost(id, rev);
                }
                self.selection(doc, Cursor::read(p));
            }
            "winc/modeChanged" if doc == self.active => {
                let mode = EditorMode::read(p);
                if mode != self.mode
                    && !self
                        .shown
                        .as_ref()
                        .is_some_and(|s| s.kind().allowed_in(mode))
                {
                    self.invalidate();
                }
                self.mode = mode;
            }
            "winc/action" => self.action(p["action"].as_str().unwrap_or("")),
            "winc/statusClicked" => self.status_clicked(p),
            "winc/ghostTextAccepted" | "winc/ghostTextDismissed" => {
                self.suggestion_event(p, Kind::Completion, method == "winc/ghostTextAccepted")
            }
            "winc/editSuggestionAccepted" | "winc/editSuggestionDismissed" => {
                self.suggestion_event(p, Kind::Edit, method == "winc/editSuggestionAccepted")
            }
            "winc/exit" => self.exit = true,
            _ => (),
        }
    }

    fn idle_status(&mut self) {
        if self.config.enabled() {
            self.set_status("待命", "打开匹配的本地文件后连接，点击查看账户");
        } else {
            self.set_status("已关闭", "行内补全与下一处编辑均已关闭");
        }
    }

    fn settings(&mut self, p: &Value) {
        let cfg = Config::read(p);
        if cfg == self.config {
            return;
        }
        self.invalidate();
        self.dirty = None;
        self.after_accept = None;
        let restart =
            self.config.server != cfg.server || self.config.node != cfg.node || !cfg.enabled();
        if restart {
            self.stop();
        }
        self.config = cfg;
        self.refresh_privacy(None);
        let removed: Vec<_> = self
            .docs
            .values()
            .filter(|d| !self.config.enabled() || !self.config.matches(&d.language, &d.path))
            .map(|d| d.id)
            .collect();
        for id in removed {
            self.forget(id);
        }
        self.needs_snapshot.clear();
        if self.config.enabled() {
            for (&id, (language, path)) in &self.followed {
                if !self.docs.contains_key(&id)
                    && !self.protected.contains(&id)
                    && self.config.matches(language, path)
                {
                    self.needs_snapshot.insert(id);
                }
            }
            if self.cls.initialized {
                self.lsp("workspace/didChangeConfiguration", json!({"settings":{}}));
            }
            if let Some(id) = self.active {
                if self.needs_snapshot.contains(&id) {
                    self.snapshot(Some(id), None);
                } else if self.docs.contains_key(&id) {
                    self.start(false);
                }
            }
        }
        if self.cls.process.is_none() && !self.cls.failed {
            self.idle_status();
        }
        self.focus();
    }

    fn workspace(&mut self) {
        let next = config::folders(&self.root, &self.extra);
        if self.cls.initialized && next != self.folders {
            let added: Vec<_> = next.iter().filter(|f| !self.folders.contains(f)).collect();
            let removed: Vec<_> = self.folders.iter().filter(|f| !next.contains(f)).collect();
            self.lsp(
                "workspace/didChangeWorkspaceFolders",
                json!({"event":{"added":added,"removed":removed}}),
            );
        }
        self.folders = next;
        self.refresh_privacy(None);
    }

    fn open(&mut self, p: &Value) {
        let Some(id) = p["document"].as_u64() else {
            return;
        };
        if let (Some(lang), Some(path)) = (p["language"].as_str(), p["path"].as_str()) {
            self.followed.insert(id, (lang.to_owned(), path.to_owned()));
        }
        self.needs_snapshot.remove(&id);
        if self.docs.contains_key(&id) {
            self.forget(id);
        }
        self.refresh_privacy(Some(id));
        if self.protected.contains(&id) {
            return;
        }
        if self.docs.len() >= MAX_OPEN && self.active != Some(id) {
            if self.config.enabled()
                && p["remote"].is_null()
                && p["readOnly"] != true
                && self
                    .followed
                    .get(&id)
                    .is_some_and(|(language, path)| self.config.matches(language, path))
            {
                self.needs_snapshot.insert(id);
            }
            return;
        }
        if let Some(d) = Document::open(p, &self.config) {
            // LSP allows only one open snapshot per URI.
            if self.docs.values().any(|other| other.uri == d.uri) {
                return;
            }
            if self.docs.len() >= MAX_OPEN
                && let Some(old) = self.recency.pop_front()
            {
                self.forget(old);
                self.needs_snapshot.insert(old);
            }
            self.docs.insert(id, d);
            self.recency.push_back(id);
            if self.active == Some(id) {
                self.start(false);
            }
            self.sync_one(id);
            self.focus();
        }
    }

    // Re-evaluate the bounded working set and the active/candidate file,
    // rather than walking the project. Drop text and invalidate all pending
    // predictions if any previously known context becomes protected.
    pub(super) fn refresh_privacy(&mut self, candidate: Option<u64>) {
        let ids: std::collections::HashSet<_> = self
            .docs
            .keys()
            .copied()
            .chain(self.active)
            .chain(candidate)
            .collect();
        self.privacy.begin(&self.folders);
        let mut newly_blocked = Vec::new();
        let mut newly_allowed = Vec::new();
        for id in ids {
            let Some((lang, path)) = self.followed.get(&id) else {
                continue;
            };
            if self.privacy.blocked(path, self.config.respect_gitignore) {
                if self.protected.insert(id) || self.docs.contains_key(&id) {
                    newly_blocked.push(id);
                }
            } else if self.protected.remove(&id)
                && self.config.enabled()
                && self.config.matches(lang, path)
            {
                newly_allowed.push(id);
            }
        }
        if !newly_blocked.is_empty() {
            self.invalidate();
            for id in newly_blocked {
                self.needs_snapshot.remove(&id);
                self.forget(id);
            }
            self.focus();
        }
        for id in newly_allowed {
            // Only the active file can obtain a fresh snapshot immediately.
            // Background tabs resume when activated; never use old text.
            if candidate != Some(id) {
                self.needs_snapshot.insert(id);
                if self.active == Some(id) {
                    self.snapshot(Some(id), None);
                }
            }
        }
        let indicator = self.active.is_some_and(|id| self.protected.contains(&id));
        if indicator != self.privacy_indicator {
            self.privacy_indicator = indicator;
            self.tell("winc/setStatus", if indicator {
                json!({"id":"privacy","text":"Copilot · 已保护","tooltip":"此文件被本地隐私规则排除，不同步至 CLS"})
            } else { json!({"id":"privacy","text":null}) });
        }
        self.privacy_due = (!self.docs.is_empty() || self.active.is_some())
            .then(|| Instant::now() + Duration::from_secs(1));
    }

    fn invalidate_document(&mut self, id: u64) {
        // A background target may close or be renamed while getEditor is
        // still verifying the source. A reused id and revision are not enough.
        if self.active == Some(id)
            || self
                .shown
                .as_ref()
                .is_some_and(|s| s.target == id || s.origin.doc == id)
            || self
                .host
                .values()
                .any(|p| matches!(&p.kind, HostCall::Verify(s) if s.target == id))
        {
            self.invalidate();
        }
    }

    fn forget(&mut self, id: u64) {
        self.recency.retain(|&i| i != id);
        self.invalidate_document(id);
        if self.dirty.is_some_and(|d| d.0 == id) {
            self.dirty = None;
        }
        if self.after_accept.is_some_and(|d| d.0 == id) {
            self.after_accept = None;
        }
        if let Some(doc) = self.docs.remove(&id)
            && doc.synced
        {
            self.lsp(
                "textDocument/didClose",
                json!({"textDocument":{"uri":doc.uri}}),
            );
        }
    }

    fn change(&mut self, p: &Value) {
        let (Some(id), Some(rev)) = (p["document"].as_u64(), p["revision"].as_u64()) else {
            return;
        };
        let Some(doc) = self.docs.get(&id) else {
            return;
        };
        let base = doc.revision;
        if rev <= base {
            return;
        }
        self.clear_advanced_ghost(id, rev);
        let active = self.active == Some(id);
        self.invalidate_document(id);
        let Some(doc) = self.docs.get_mut(&id) else {
            return;
        };
        let Some(changes) = doc.change(p) else {
            self.forget(id);
            if p["text"]
                .as_str()
                .is_some_and(|s| s.len() > crate::document::MAX_BYTES)
            {
                return;
            }
            self.needs_snapshot.insert(id);
            if active {
                self.snapshot(Some(id), None);
            }
            return;
        };
        if doc.synced {
            self.lsp("textDocument/didChange", changes);
        }
        if !active {
            return;
        }
        let accepted = self.after_accept.take() == Some((id, base));
        let reason = if accepted {
            Trigger::PostAccept
        } else {
            Trigger::Typing
        };
        self.dirty = Some((id, rev, reason));
        self.consume_change();
    }

    fn activate(&mut self, id: Option<u64>) {
        if id == self.active {
            return;
        }
        let jumping = self.jump.is_some_and(|(c, _)| Some(c.doc) == id);
        if !jumping {
            self.invalidate();
        }
        self.active = id;
        self.refresh_privacy(None);
        self.cursor = None;
        self.mode = EditorMode::Typing;
        self.dirty = None;
        self.after_accept = None;
        if let Some(id) = id {
            if self.needs_snapshot.contains(&id) {
                self.snapshot(Some(id), None);
            }
            if self.docs.contains_key(&id) {
                self.recency.retain(|&i| i != id);
                self.recency.push_back(id);
                self.start(false);
            }
        }
        self.focus();
    }

    // Winc coalesces selection events (50 ms) independently of text batches.
    // Pair by document AND revision, regardless of which arrived first.
    fn selection(&mut self, id: Option<u64>, cursor: Option<Cursor>) {
        self.activate(id);
        if self.cursor == cursor {
            return;
        } // includes scroll-only events
        if self.jump.is_some_and(|j| Some(j.0) == cursor) {
            self.jump = None;
            self.cursor = cursor;
            if let Some(c) = cursor {
                self.arrived(c);
            }
            return;
        }
        // Winc's first Tab may unfold and reveal an offscreen edit. This
        // changes the caret, not the revision, and must not cancel the edit.
        if let (Some(c), Some(s)) = (cursor, &self.shown)
            && s.kind() == Kind::Edit
            && s.target == c.doc
            && s.revision == c.revision
            && s.position() == c.at
        {
            self.cursor = cursor;
            return;
        }
        let previous = self.cursor;
        self.invalidate();
        self.cursor = cursor;
        let Some(c) = cursor else {
            self.dirty = None;
            return;
        };
        if self.consume_change() {
            return;
        }
        if previous.is_some_and(|old| old.doc == c.doc && old.revision == c.revision)
            && self
                .docs
                .get(&c.doc)
                .is_some_and(|d| d.touched && d.revision == c.revision)
        {
            self.schedule(Trigger::CaretMove);
        }
    }

    fn consume_change(&mut self) -> bool {
        if let (Some(c), Some((doc, rev, trigger))) = (self.cursor, self.dirty)
            && c.doc == doc
            && c.revision == rev
        {
            self.dirty = None;
            self.schedule(trigger);
            return true;
        }
        false
    }

    fn sync_one(&mut self, id: u64) {
        if !self.cls.authorized || !self.cls.initialized {
            return;
        }
        if let Some(doc) = self.docs.get_mut(&id)
            && !doc.synced
        {
            doc.synced = true;
            let params = doc.opening();
            self.lsp("textDocument/didOpen", params);
        }
    }

    pub(super) fn sync_all(&mut self) {
        self.refresh_privacy(None);
        let ids: Vec<_> = self.docs.keys().copied().collect();
        for id in ids {
            self.sync_one(id);
        }
        self.focus();
    }

    pub(super) fn unsync_all(&mut self) {
        let mut uris = Vec::new();
        for doc in self.docs.values_mut().filter(|d| d.synced) {
            doc.synced = false;
            uris.push(doc.uri.clone());
        }
        if self.cls.focus.take().is_some() {
            self.lsp("textDocument/didFocus", json!({}));
        }
        for uri in uris {
            self.lsp("textDocument/didClose", json!({"textDocument":{"uri":uri}}));
        }
    }

    fn focus(&mut self) {
        let doc = self
            .active
            .and_then(|id| self.docs.get(&id))
            .filter(|d| d.synced);
        let id = doc.map(|d| d.id);
        if id == self.cls.focus {
            return;
        }
        self.cls.focus = id;
        self.cls.inactive = false;
        let params = doc.map_or_else(|| json!({}), |d| json!({"textDocument":{"uri":d.uri}}));
        self.lsp("textDocument/didFocus", params);
    }

    pub(super) fn snapshot(&mut self, id: Option<u64>, manual: Option<Trigger>) {
        if id.is_some_and(|id| self.protected.contains(&id)) {
            if manual.is_some() {
                self.notify("此文件已受隐私规则保护，不会请求建议", false);
            }
            return;
        }
        if manual.is_none()
            && self
                .host
                .values()
                .any(|p| matches!(p.kind,HostCall::Snapshot(i,_) if i==id))
        {
            return;
        }
        self.ask(
            "winc/getEditor",
            json!({"text":true}),
            HostCall::Snapshot(id, manual),
        );
    }

    pub(super) fn got_snapshot(&mut self, id: Option<u64>, manual: Option<Trigger>, p: &Value) {
        let Some(doc) = p["document"].as_u64() else {
            if manual.is_some() {
                self.notify("请在可编辑的本地代码文件中触发建议", false);
            }
            return;
        };
        if id.is_some_and(|id| doc != id)
            || self.active.is_some_and(|a| a != doc)
            || (manual.is_none()
                && (self.active != Some(doc) || !self.needs_snapshot.contains(&doc)))
        {
            return;
        }
        if self
            .docs
            .get(&doc)
            .is_some_and(|d| Some(d.revision) > p["revision"].as_u64())
        {
            return;
        }
        self.activate(Some(doc));
        if !self.docs.get(&doc).is_some_and(|d| {
            Some(d.revision) == p["revision"].as_u64()
                && p["path"] == d.path
                && p["language"] == d.language
                && p["remote"].is_null()
                && p["readOnly"] != true
        }) {
            self.open(p);
        }
        self.mode = EditorMode::read(p);
        self.cursor = Cursor::read(p);
        if let Some(trigger) = manual {
            if !self.docs.contains_key(&doc) {
                self.notify(
                    "此文件未匹配规则、只读、过大或不是本地文件，请检查插件设置",
                    false,
                );
            } else if self.cursor.is_none() {
                self.notify("请使用单个光标并取消选区", false);
            } else if self.mode == EditorMode::Paused
                || (trigger == Trigger::ManualInline && self.mode == EditorMode::EditsOnly)
            {
                self.notify("请先完成 Vim 命令。行内补全需要进入插入模式", false);
            } else {
                self.start(true);
                self.schedule(trigger);
            }
        }
    }

    pub(super) fn schedule(&mut self, trigger: Trigger) {
        let Some(cursor) = self.cursor else {
            return;
        };
        if self.active != Some(cursor.doc) {
            return;
        }
        let Some(query) = Query::new(cursor, trigger, &self.config, self.mode) else {
            return;
        };
        if !self.cls.authorized || self.cls.inactive || self.cooling() {
            if trigger.manual() {
                self.notify(&format!("{} · {}", self.status, self.detail), false);
            }
            return;
        }
        let delay = match trigger {
            Trigger::ManualEdit | Trigger::ManualInline => 0,
            Trigger::CaretMove => self.config.debounce.max(500),
            _ => self.config.debounce,
        };
        self.scheduled = Some((Instant::now() + Duration::from_millis(delay), query));
    }

    pub(super) fn predict(&mut self, q: Query) {
        self.refresh_privacy(None);
        if !self.current(q.cursor)
            || !self.cls.authorized
            || self.cls.inactive
            || self.cooling()
            || self.shown.is_some()
        {
            return;
        }
        let Some(doc) = self.docs.get(&q.cursor.doc) else {
            return;
        };
        if let Some((method, params)) = q.request(doc, &self.config) {
            self.call(method, params, Call::Predict(q));
        }
    }

    fn current(&self, c: Cursor) -> bool {
        self.mode != EditorMode::Paused
            && self.active == Some(c.doc)
            && self.cursor == Some(c)
            && self
                .docs
                .get(&c.doc)
                .is_some_and(|d| d.synced && d.revision == c.revision)
    }

    pub(super) fn prediction(&mut self, id: u64, q: Query, result: &Value) {
        if !self.current(q.cursor) {
            self.ignore_result(q.api, result);
            return;
        }
        if let Some(s) = Suggestion::parse(id, q, result, &self.docs) {
            // A freshly read snapshot catches caret changes not yet dispatched
            // by Winc's throttled selection watcher.
            self.ask("winc/getEditor", json!({"text":false}), HostCall::Verify(s));
        } else {
            self.ignore_result(q.api, result);
            if q.trigger.manual() {
                self.notify("没有可安全显示的建议", false);
            }
        }
    }

    pub(super) fn verified(&mut self, s: Suggestion, p: &Value) {
        if self.current(s.origin)
            && s.kind().allowed_in(self.mode)
            && s.kind().allowed_in(EditorMode::read(p))
            && self.matches_editor(s.origin, p)
            && self
                .docs
                .get(&s.target)
                .is_some_and(|d| d.synced && d.revision == s.revision)
        {
            self.display(s);
        } else {
            self.dismissed(&s, false);
        }
    }

    fn matches_editor(&self, cursor: Cursor, p: &Value) -> bool {
        Cursor::read(p) == Some(cursor)
            && p["readOnly"] != true
            && self.docs.get(&cursor.doc).is_some_and(|d| {
                p["path"] == d.path
                    && p["language"] == d.language
                    && p["remote"].is_null()
                    && d.revision == cursor.revision
                    && d.synced
            })
    }

    pub(super) fn invalidate(&mut self) {
        self.scheduled = None;
        let ids: Vec<_> = self
            .cls
            .pending
            .iter()
            .filter(|(_, p)| matches!(p.kind, Call::Predict(_)))
            .map(|(&k, _)| k)
            .collect();
        for id in ids {
            if let Some(Pending {
                kind: Call::Predict(q),
                ..
            }) = self.cls.pending.remove(&id)
            {
                self.remember_cancel(id, q.api);
                self.lsp("$/cancelRequest", json!({"id":id}));
            }
        }
        let ids: Vec<_> = self
            .host
            .iter()
            .filter(|(_, p)| matches!(p.kind, HostCall::Verify(_) | HostCall::Snapshot(_, Some(_))))
            .map(|(&k, _)| k)
            .collect();
        for id in ids {
            if let Some(Pending {
                kind: HostCall::Verify(s),
                ..
            }) = self.host.remove(&id)
            {
                self.dismissed(&s, false);
            }
            self.tell("$/cancelRequest", json!({"id":id}));
        }
        self.clear();
    }
}
