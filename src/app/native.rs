//! Winc owns the preview, Tab/Escape handling, and the undo transaction.
//! Only the active document can keep a native suggestion.
use super::*;
use std::path::Path;

impl App {
    pub(super) fn display(&mut self, s: Suggestion) {
        if self.shown.is_some() {
            self.dismissed(&s, false);
            return;
        }
        if s.origin.doc != s.target {
            // Never open another file in response to a network result. A link
            // is not a preview and cannot accept an edit.
            let path = &self.docs[&s.target].path;
            let name = Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path);
            let line = s.position().line;
            self.tell(
                "winc/setStatus",
                json!({
                    "id": format!("next-{}", s.serial),
                    "text": format!("↗ NES · {}:{line}", short(name, 30)),
                    "tooltip": format!("点击转到 {path} 第 {line} 行预览建议")
                }),
            );
        } else {
            let (method, params) = s.show();
            self.tell(method, params);
            let (method, params) = s.shown();
            self.lsp(method, params);
        }
        self.shown = Some(s);
    }

    pub(super) fn status_clicked(&mut self, p: &Value) {
        if p["id"] == "privacy" {
            self.notify("此文件被本地隐私规则排除，不同步至 CLS", false);
            return;
        }
        if p["id"] == "connection" {
            self.account();
            return;
        }
        let Some(s) = &self.shown else { return };
        if s.origin.doc == s.target
            || self.jump.is_some()
            || p["id"] != format!("next-{}", s.serial)
            || self.active != Some(s.origin.doc)
        {
            return;
        }
        let Some(d) = self
            .docs
            .get(&s.target)
            .filter(|d| d.synced && d.revision == s.revision)
        else {
            self.clear();
            return;
        };
        let at = s.position();
        let cursor = Cursor {
            doc: s.target,
            revision: s.revision,
            at,
        };
        self.jump = Some((cursor, Instant::now() + Duration::from_secs(3)));
        self.tell(
            "winc/openFile",
            json!({
                "path":d.path, "view":"text", "line":at.line, "column":at.column
            }),
        );
    }

    fn remove_link(&mut self, s: &Suggestion) {
        self.tell(
            "winc/setStatus",
            json!({"id":format!("next-{}",s.serial), "text":null}),
        );
    }

    pub(super) fn arrived(&mut self, cursor: Cursor) {
        let Some(mut s) = self.shown.take() else {
            return;
        };
        self.remove_link(&s);
        // Check the newly active path, revision, selection and editability
        // through the same verification as a suggestion in the current file.
        s.origin = cursor;
        self.ask("winc/getEditor", json!({"text":false}), HostCall::Verify(s));
    }

    pub(super) fn clear(&mut self) {
        self.jump = None;
        let Some(s) = self.shown.take() else { return };
        if s.origin.doc != s.target {
            self.remove_link(&s);
        } else if s.kind() == Kind::Edit {
            // Empty text with a range is a deletion. Only a null range clears.
            self.tell(
                "winc/setEditSuggestion",
                json!({
                    "document":s.target, "revision":s.revision, "range":null
                }),
            );
        } else {
            self.tell(
                "winc/setGhostText",
                json!({
                    "document":s.target, "revision":s.revision, "position":s.position(), "text":""
                }),
            );
        }
        self.dismissed(&s, false);
    }

    // Winc can rebase a ghost when the user types part of its prefix. A clear
    // on the old revision would miss it. Edits never follow a changed revision.
    pub(super) fn clear_advanced_ghost(&mut self, doc: u64, revision: u64) {
        if self.shown.as_ref().is_some_and(|s| {
            s.kind() == Kind::Completion && s.target == doc && s.revision < revision
        }) {
            self.shown = None;
            self.tell(
                "winc/setGhostText",
                json!({
                    "document":doc,"revision":revision,"position":{"line":1,"column":1},"text":""
                }),
            );
        }
    }

    // Winc reports the start of the consumed range, not the old caret or
    // the resulting caret. Neither a revision nor a suggestion id is sent.
    pub(super) fn suggestion_event(&mut self, p: &Value, kind: Kind, accepted: bool) {
        let Some(s) = &self.shown else { return };
        if s.origin.doc != s.target
            || s.kind() != kind
            || p["document"] != s.target
            || serde_json::from_value::<Point>(p["position"].clone()).ok() != Some(s.position())
        {
            return;
        }
        // The host has already removed the preview. Never send a second write.
        let s = self.shown.take().unwrap();
        if accepted {
            self.accepted(&s);
        } else {
            self.dismissed(&s, p["reason"] == "escape");
        }
    }
}
