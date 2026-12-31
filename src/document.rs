//! Winc positions count Unicode scalar values from 1. LSP counts UTF-16
//! code units from 0. Never round an invalid server range to nearby text.
use crate::config::{Config, file_uri, language_id};
use ropey::{Rope, RopeSlice};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_BYTES: usize = 1 << 20;

/// Winc accepts edit suggestions in idle Vim normal mode too. Ghost text
/// requires a typing caret, and pending Vim commands keep their own keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMode {
    Typing,
    EditsOnly,
    Paused,
}

impl EditorMode {
    pub fn read(p: &Value) -> Self {
        let vim = &p["vim"];
        if vim.is_null() {
            return Self::Typing;
        }
        match vim["mode"].as_str() {
            Some("insert" | "replace") => Self::Typing,
            Some("normal") if vim["pending"].as_str() == Some("") => Self::EditsOnly,
            _ => Self::Paused,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub doc: u64,
    pub revision: u64,
    pub at: Point,
}

impl Cursor {
    pub fn read(p: &Value) -> Option<Self> {
        let [sel] = p["selections"].as_array()?.as_slice() else {
            return None;
        };
        let at: Point = serde_json::from_value(sel["start"].clone()).ok()?;
        let end: Point = serde_json::from_value(sel["end"].clone()).ok()?;
        if at != end || at.line == 0 || at.column == 0 {
            return None;
        }
        Some(Self {
            doc: p["document"].as_u64()?,
            revision: p["revision"].as_u64()?,
            at,
        })
    }
}

fn line_text(text: &Rope, n: usize) -> Option<RopeSlice<'_>> {
    let line = text.get_line(n)?;
    let mut len = line.len_chars();
    if len != 0 && line.char(len - 1) == '\n' {
        len -= 1;
    }
    if len != 0 && line.char(len - 1) == '\r' {
        len -= 1;
    }
    Some(line.slice(..len))
}

impl Point {
    fn locate(self, text: &Rope) -> Option<(usize, Position)> {
        let line = self.line.checked_sub(1)?;
        let col = self.column.checked_sub(1)?;
        let character = line_text(text, line)?.try_char_to_utf16_cu(col).ok()?;
        Some((text.line_to_char(line) + col, Position { line, character }))
    }
}

impl Position {
    fn point(self, text: &Rope) -> Option<Point> {
        let slice = line_text(text, self.line)?;
        let col = slice.try_utf16_cu_to_char(self.character).ok()?;
        if slice.char_to_utf16_cu(col) != self.character {
            return None;
        }
        Some(Point {
            line: self.line + 1,
            column: col + 1,
        })
    }
}

#[derive(Debug)]
pub struct Document {
    pub id: u64,
    pub revision: u64,
    pub path: String,
    pub uri: String,
    pub language: String,
    pub text: Rope,
    pub synced: bool,
    pub touched: bool,
}

impl Document {
    pub fn open(p: &Value, cfg: &Config) -> Option<Self> {
        let text = p["text"].as_str()?;
        let path = p["path"].as_str()?;
        let language = p["language"].as_str()?;
        if !p["remote"].is_null()
            || p["readOnly"] == true
            || text.len() > MAX_BYTES
            || text.contains('\0')
            || !cfg.enabled()
            || !cfg.matches(language, path)
            || path
                .split(['/', '\\'])
                .any(|part| part.eq_ignore_ascii_case(".git"))
        {
            return None;
        }
        Some(Self {
            id: p["document"].as_u64()?,
            revision: p["revision"].as_u64()?,
            path: path.to_owned(),
            uri: file_uri(path)?,
            language: language.to_owned(),
            text: Rope::from_str(text),
            synced: false,
            touched: false,
        })
    }

    pub fn position(&self, at: Point) -> Option<Position> {
        Some(at.locate(&self.text)?.1)
    }

    pub fn range(&self, range: &Value) -> Option<(Point, Point)> {
        let parse = |v: &Value| {
            serde_json::from_value::<Position>(v.clone())
                .ok()?
                .point(&self.text)
        };
        let start = parse(&range["start"])?;
        let end = parse(&range["end"])?;
        (start <= end).then_some((start, end))
    }

    pub fn slice(&self, start: Point, end: Point) -> Option<RopeSlice<'_>> {
        let a = start.locate(&self.text)?.0;
        let b = end.locate(&self.text)?.0;
        self.text.get_slice(a..b)
    }

    pub fn line(&self, line: usize) -> Option<RopeSlice<'_>> {
        line_text(&self.text, line.checked_sub(1)?)
    }

    pub fn key(&self) -> Value {
        json!({"uri":self.uri,"version":self.revision})
    }

    pub fn opening(&self) -> Value {
        json!({"textDocument":{
            "uri":self.uri,"version":self.revision,
            "languageId":language_id(&self.language,&self.path),"text":self.text.to_string()
        }})
    }

    // Apply a Winc batch transactionally. Each range is relative to the previous
    // change, including when a previous change just introduced a new line.
    pub fn change(&mut self, p: &Value) -> Option<Value> {
        let revision = p["revision"].as_u64()?;
        if revision <= self.revision {
            return None;
        }
        let mut text = self.text.clone();
        let mut edits = Vec::new();
        if let Some(full) = p["text"].as_str() {
            if full.len() > MAX_BYTES || full.contains('\0') {
                return None;
            }
            let line = text.len_lines() - 1;
            let character = line_text(&text, line)?.len_utf16_cu();
            edits.push(json!({
                "range":{"start":{"line":0,"character":0},"end":{"line":line,"character":character}},
                "text":full
            }));
            text = Rope::from_str(full);
        } else {
            if p["baseRevision"].as_u64()? != self.revision {
                return None;
            }
            for c in p["changes"].as_array()? {
                let point = |v: &Value| {
                    serde_json::from_value::<Point>(v.clone())
                        .ok()?
                        .locate(&text)
                };
                let (a, start) = point(&c["start"])?;
                let (b, end) = point(&c["end"])?;
                let inserted = c["text"].as_str()?;
                if a > b || inserted.contains('\0') || inserted.len() > MAX_BYTES {
                    return None;
                }
                text.remove(a..b);
                if text.len_bytes() + inserted.len() > MAX_BYTES {
                    return None;
                }
                text.insert(a, inserted);
                edits.push(json!({"range":{"start":start,"end":end},"text":inserted}));
            }
            if edits.is_empty() {
                return None;
            }
        }
        self.text = text;
        self.revision = revision;
        self.touched = true;
        Some(json!({"textDocument":self.key(),"contentChanges":edits}))
    }
}

#[cfg(test)]
pub fn sample(text: &str) -> Document {
    let path = if cfg!(windows) {
        r"C:\work\项目 #1.rs"
    } else {
        "/work/项目 #1.rs"
    };
    Document::open(
        &json!({"document":7,"revision":3,"text":text,"language":"rust","path":path}),
        &Config::read(&Value::Null),
    )
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_crlf() {
        let d = sample("中🎮a\r\nx\n");
        assert!(d.uri.ends_with("/%E9%A1%B9%E7%9B%AE%20%231.rs"));
        let at = Point { line: 1, column: 3 };
        assert_eq!(
            d.position(at),
            Some(Position {
                line: 0,
                character: 3
            })
        );
        assert_eq!(d.position(at).unwrap().point(&d.text), Some(at));
        assert!(
            Position {
                line: 0,
                character: 2
            }
            .point(&d.text)
            .is_none()
        );
        assert!(
            Position {
                line: 0,
                character: 5
            }
            .point(&d.text)
            .is_none()
        );
        assert!(d.position(Point { line: 0, column: 1 }).is_none());
        assert!(d.position(Point { line: 1, column: 5 }).is_none());
        assert_eq!(d.line(3).unwrap().len_chars(), 0);
    }

    #[test]
    fn sequential_and_snapshot_changes() {
        let mut d = sample("😀a\r\nz");
        let result = d
            .change(&json!({"revision":5,"baseRevision":3,"changes":[
                {"start":{"line":1,"column":2},"end":{"line":1,"column":3},"text":"b\r\n中"},
                {"start":{"line":2,"column":2},"end":{"line":3,"column":1},"text":"!"}
            ]}))
            .unwrap();
        assert_eq!(d.text, "😀b\r\n中!z");
        assert_eq!(
            result["contentChanges"][0]["range"]["start"]["character"],
            2
        );
        assert_eq!(result["textDocument"]["version"], 5);
        let result = d.change(&json!({"revision":8,"text":"new"})).unwrap();
        assert_eq!(
            result["contentChanges"][0]["range"]["end"],
            json!({"line":1,"character":3})
        );
        assert_eq!(d.text, "new");
    }

    #[test]
    fn no_partial_application() {
        let mut d = sample("unchanged");
        assert!(
            d.change(&json!({"revision":4,"baseRevision":2,"changes":[]}))
                .is_none()
        );
        assert!(
            d.change(&json!({"revision":4,"baseRevision":3,"changes":[
                {"start":{"line":1,"column":1},"end":{"line":1,"column":2},"text":""},
                {"start":{"line":99,"column":1},"end":{"line":99,"column":2},"text":""}
            ]}))
            .is_none()
        );
        assert_eq!(d.text, "unchanged");
        assert_eq!(d.revision, 3);
    }
}
