use crate::config::Config;
use crate::document::{Cursor, Document, EditorMode, Point};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

// Winc checks both sides of the replacement independently. The source
// is counted in the document's actual encoding of line breaks.
const MAX_BYTES: usize = 16 << 10;
const MAX_LINES: usize = 64;
const MAX_LINE_CHARS: usize = 10_000;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Typing,
    CaretMove,
    PostAccept,
    ManualInline,
    ManualEdit,
}

impl Trigger {
    pub fn manual(self) -> bool {
        matches!(self, Self::ManualInline | Self::ManualEdit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Unified,
    Completion,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Completion,
    Edit,
}

impl Kind {
    pub fn allowed_in(self, mode: EditorMode) -> bool {
        mode == EditorMode::Typing || (self == Self::Edit && mode == EditorMode::EditsOnly)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Query {
    pub cursor: Cursor,
    pub trigger: Trigger,
    pub api: Api,
    pub inline: bool,
    pub nes: bool,
}

impl Query {
    pub fn new(cursor: Cursor, trigger: Trigger, cfg: &Config, mode: EditorMode) -> Option<Self> {
        use Trigger::*;
        let inline = cfg.inline
            && Kind::Completion.allowed_in(mode)
            && matches!(trigger, Typing | ManualInline);
        let nes = cfg.nes && Kind::Edit.allowed_in(mode) && trigger != ManualInline;
        let api = match (inline, nes) {
            (true, true) => Api::Unified,
            (true, false) => Api::Completion,
            (false, true) if !trigger.manual() && cfg.inline => Api::Unified,
            (false, true) => Api::Edit,
            (false, false) => return None,
        };
        Some(Self {
            cursor,
            trigger,
            api,
            inline,
            nes,
        })
    }

    pub fn request(&self, doc: &Document, cfg: &Config) -> Option<(&'static str, Value)> {
        if !doc.synced || doc.revision != self.cursor.revision {
            return None;
        }
        let mut p = json!({"textDocument":doc.key(),"position":doc.position(self.cursor.at)?});
        let method = match self.api {
            Api::Unified => {
                p["reason"] = json!(match self.trigger {
                    Trigger::Typing => "typing",
                    Trigger::CaretMove => "caretMove",
                    Trigger::PostAccept => "postAccept",
                    _ => return None,
                });
                p["include"] = json!({"completions":self.inline, "edits":self.nes});
                p["formattingOptions"] = cfg.formatting();
                "textDocument/copilotSuggest"
            }
            Api::Completion => {
                p["context"] = json!({"triggerKind":if self.trigger.manual(){1}else{2}});
                p["formattingOptions"] = cfg.formatting();
                "textDocument/inlineCompletion"
            }
            Api::Edit => "textDocument/copilotInlineEdit",
        };
        Some((method, p))
    }
}

fn normalized(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn fits_text(text: &str) -> bool {
    text.len() <= MAX_BYTES && text.split('\n').count() <= MAX_LINES
}

fn safe_text(s: &str) -> bool {
    !s.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    })
}

// A Winc ghost can insert once and only at the caret. Prove that the LSP
// replacement is exactly that insertion, including text already to its right.
fn insertion(
    doc: &Document,
    at: Point,
    start: Point,
    end: Point,
    text: &str,
    layout: &Value,
) -> Option<String> {
    if at < start || at > end {
        return None;
    }
    let left = normalized(&doc.slice(start, at)?.to_string());
    let right = normalized(&doc.slice(at, end)?.to_string());
    let insert = text.strip_prefix(&left)?.strip_suffix(&right)?;
    if insert.is_empty() || !fits_text(insert) {
        return None;
    }
    if !layout.is_null() {
        let line = doc.line(at.line)?;
        let mut rest = line.get_slice(at.column - 1..)?;
        let mut addition = String::new();
        if let Some(indent) = layout["indent"].as_str() {
            let before = line.get_slice(..at.column - 1)?.to_string();
            addition.push_str(indent.strip_prefix(&before)?);
        }
        let mut skipped = false;
        for seg in layout["segments"].as_array()? {
            let s = seg["text"].as_str()?;
            if seg["skip"] == true {
                let n = s.chars().count();
                if rest.get_slice(..n)? != s {
                    return None;
                }
                rest = rest.get_slice(n..)?;
                skipped |= n != 0;
            } else {
                if skipped && !s.is_empty() {
                    return None;
                }
                addition.push_str(s);
            }
        }
        if normalized(&addition) != insert {
            return None;
        }
    }
    Some(insert.to_owned())
}

#[derive(Debug)]
struct Edit {
    start: Point,
    end: Point,
    text: String,
}

#[derive(Debug)]
enum View {
    Ghost(String),
    Edit(Edit),
}

#[derive(Debug)]
pub struct Suggestion {
    pub serial: u64,
    pub origin: Cursor,
    pub target: u64,
    pub revision: u64,
    pub item: Value,
    view: View,
}

fn target_matches(doc: &Document, target: &Value) -> bool {
    if target["version"].as_u64() != Some(doc.revision) {
        return false;
    }
    let Some(uri) = target["uri"].as_str() else {
        return false;
    };
    if uri == doc.uri {
        return true;
    }
    // Some clients percent-encode the drive colon. Compare only local file URIs.
    let Ok(url) = url::Url::parse(uri) else {
        return false;
    };
    if url.scheme() != "file"
        || url.host().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    url.to_file_path().is_ok_and(|path| {
        path == Path::new(&doc.path)
            || (cfg!(windows)
                && path
                    .to_string_lossy()
                    .replace('/', "\\")
                    .eq_ignore_ascii_case(&doc.path.replace('/', "\\")))
    })
}

impl Suggestion {
    pub fn parse(
        serial: u64,
        q: Query,
        result: &Value,
        docs: &HashMap<u64, Document>,
    ) -> Option<Self> {
        let origin = q.cursor;
        let source = docs.get(&origin.doc)?;
        if !source.synced || source.revision != origin.revision {
            return None;
        }
        let (kind, presentation, item, target) = match q.api {
            Api::Unified => {
                let s = &result["suggestion"];
                let [item] = s["items"].as_array()?.as_slice() else {
                    return None;
                };
                let kind = match s["kind"].as_str()? {
                    "completion" => Kind::Completion,
                    "edit" | "jump" => Kind::Edit,
                    _ => return None,
                };
                (kind, s["presentation"].as_str()?, item, &s["target"])
            }
            Api::Completion => (
                Kind::Completion,
                "ghostText",
                result["items"].as_array()?.first()?,
                &Value::Null,
            ),
            Api::Edit => {
                let item = result["edits"].as_array()?.first()?;
                (Kind::Edit, "diff", item, &item["textDocument"])
            }
        };
        if (kind == Kind::Edit && !q.nes) || (kind == Kind::Completion && !q.inline) {
            return None;
        }
        let doc = if q.api == Api::Completion || target_matches(source, target) {
            source
        } else if kind == Kind::Edit && matches!(presentation, "diff" | "jump") {
            docs.values()
                .find(|d| d.synced && target_matches(d, target))?
        } else {
            return None;
        };
        let raw = item[if q.api == Api::Completion {
            "insertText"
        } else {
            "text"
        }]
        .as_str()?;
        if raw.len() > crate::document::MAX_BYTES || !safe_text(raw) {
            return None;
        }
        let new = normalized(raw);
        let (start, end) = if item["range"].is_null() && kind == Kind::Completion {
            (origin.at, origin.at)
        } else {
            doc.range(&item["range"])?
        };
        let view = match (kind, presentation) {
            (Kind::Completion, "ghostText") => View::Ghost(insertion(
                doc,
                origin.at,
                start,
                end,
                &new,
                &item["ghostTextLayout"],
            )?),
            (Kind::Edit, "diff" | "jump" | "ghostText") => {
                // The versioned replacement is authoritative for NES. Even a
                // caret layout can contain several insertions around existing
                // text, which Winc previews together as one range.
                let old = normalized(&doc.slice(start, end)?.to_string());
                if old == new || !safe_text(&old) {
                    return None;
                }
                let edit = Edit::minimal(start, &old, &new);
                edit.check_limits(doc)?;
                View::Edit(edit)
            }
            _ => return None,
        };
        Some(Self {
            serial,
            origin,
            target: doc.id,
            revision: doc.revision,
            item: item.clone(),
            view,
        })
    }

    pub fn kind(&self) -> Kind {
        match self.view {
            View::Ghost(_) => Kind::Completion,
            View::Edit(_) => Kind::Edit,
        }
    }

    pub fn position(&self) -> Point {
        match &self.view {
            View::Ghost(_) => self.origin.at,
            View::Edit(edit) => edit.start,
        }
    }

    pub fn show(&self) -> (&'static str, Value) {
        match &self.view {
            View::Ghost(text) => (
                "winc/setGhostText",
                json!({
                    "document": self.target, "revision": self.revision,
                    "position": self.origin.at, "text": text
                }),
            ),
            View::Edit(edit) => (
                "winc/setEditSuggestion",
                json!({
                    "document": self.target, "revision": self.revision,
                    "range": {"start": edit.start, "end": edit.end}, "text": edit.text
                }),
            ),
        }
    }

    pub fn shown(&self) -> (&'static str, Value) {
        if self.kind() == Kind::Edit {
            (
                "textDocument/didShowInlineEdit",
                json!({"item":self.item, "viewKind":"inlineDiff"}),
            )
        } else {
            ("textDocument/didShowCompletion", json!({"item":self.item}))
        }
    }
}

pub fn short(s: &str, limit: usize) -> String {
    if s.chars().count() <= limit {
        return s.to_owned();
    }
    s.chars()
        .take(limit.saturating_sub(1))
        .chain(['…'])
        .collect()
}

impl Edit {
    // Trim equal context from the native range, retaining the original CLS
    // item for feedback. Positions count Unicode scalars, including one per LF.
    fn minimal(start: Point, old: &str, new: &str) -> Self {
        fn advance(at: Point, s: &str) -> Point {
            s.chars().fold(at, |p, c| match c {
                '\n' => Point {
                    line: p.line + 1,
                    column: 1,
                },
                _ => Point {
                    column: p.column + 1,
                    ..p
                },
            })
        }
        let head: usize = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let tail: usize = old[head..]
            .chars()
            .rev()
            .zip(new[head..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let start = advance(start, &old[..head]);
        let old = &old[head..old.len() - tail];
        Self {
            start,
            end: advance(start, old),
            text: new[head..new.len() - tail].into(),
        }
    }

    // Winc silently drops an invalid notification. Validate the actual
    // minimized range (including CRLF), plus the full lines Winc will render.
    fn check_limits(&self, doc: &Document) -> Option<()> {
        if !fits_text(&self.text)
            || self.end.line - self.start.line >= MAX_LINES
            || doc.slice(self.start, self.end)?.len_bytes() > MAX_BYTES
        {
            return None;
        }
        for line in self.start.line..=self.end.line {
            if doc.line(line)?.len_chars() > MAX_LINE_CHARS {
                return None;
            }
        }
        let mut width = self.start.column - 1;
        for ch in self.text.chars() {
            if ch == '\n' {
                width = 0;
            } else {
                width += 1;
                if width > MAX_LINE_CHARS {
                    return None;
                }
            }
        }
        let suffix = doc.line(self.end.line)?.len_chars() - (self.end.column - 1);
        (width + suffix <= MAX_LINE_CHARS).then_some(())
    }
}
