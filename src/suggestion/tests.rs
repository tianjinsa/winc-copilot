use super::*;
use crate::document::sample;

fn at(line: usize, column: usize) -> Point {
    Point { line, column }
}

fn query(doc: &Document, point: Point) -> Query {
    Query::new(
        Cursor {
            doc: doc.id,
            revision: doc.revision,
            at: point,
        },
        Trigger::Typing,
        &Config::read(&Value::Null),
        EditorMode::Typing,
    )
    .unwrap()
}

#[test]
fn ghost_is_lossless_or_skipped() {
    let doc = sample("fn(x)");
    let caret = at(1, 5);
    let layout = json!({"segments":[{"text":" + 1"},{"text":")","skip":true}]});
    let check = |text: &str, shape: &Value| insertion(&doc, caret, at(1, 1), at(1, 6), text, shape);
    assert_eq!(check("fn(x + 1)", &layout).as_deref(), Some(" + 1"));
    assert!(check("fn(y + 1)", &layout).is_none());
    assert!(check("fn(x + 1", &layout).is_none());
    assert!(
        check(
            "fn(x + 1)",
            &json!({"segments":[{"text":" + 1"},{"text":"}","skip":true}]})
        )
        .is_none()
    );
    assert!(
        check(
            "fn(x + 1)!",
            &json!({"segments":[{"text":" + 1"},{"text":")","skip":true},{"text":"!"}]})
        )
        .is_none()
    );
}

#[test]
fn blank_line_indent_must_preserve_what_was_typed() {
    let d = sample("  ");
    let shape = json!({"indent":"    ","segments":[{"text":"return"}]});
    assert_eq!(
        insertion(&d, at(1, 3), at(1, 1), at(1, 3), "    return", &shape).as_deref(),
        Some("  return")
    );
    let narrower = json!({"indent":" ","segments":[{"text":"return"}]});
    assert!(insertion(&d, at(1, 3), at(1, 1), at(1, 3), " return", &narrower).is_none());
}

#[test]
fn minimize_unicode_and_crlf_without_changing_provider_item() {
    let mut doc = sample("🎮\r\n旧值();\r\n}");
    doc.synced = true;
    let q = query(&doc, at(1, 2));
    let raw = json!({"range":{"start":{"line":0,"character":0},"end":{"line":2,"character":1}},
        "text":"🎮\n新值();\n}","command":{"command":"github.copilot.didAcceptNextEditSuggestionItem","arguments":["k"]}});
    let result = json!({"suggestion":{"kind":"edit","presentation":"diff","target":doc.key(),"items":[raw]}});
    let docs = HashMap::from([(doc.id, doc)]);
    let s = Suggestion::parse(42, q, &result, &docs).unwrap();
    assert_eq!(s.shown().1["item"], raw);
    assert_eq!(s.position(), at(2, 1));
    assert_eq!(
        s.show(),
        (
            "winc/setEditSuggestion",
            json!({
                "document":7,"revision":3,"range":{"start":at(2,1),"end":at(2,2)},"text":"新"
            })
        )
    );
}

#[test]
fn preserve_edit_kind_when_the_server_requests_ghost_text() {
    let mut doc = sample("f()");
    doc.synced = true;
    let q = query(&doc, at(1, 3));
    let result = json!({"suggestion":{"kind":"edit","presentation":"ghostText","target":doc.key(),
        "items":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":3}},
                  "text":"f(123)","ghostTextLayout":{"segments":[{"text":"123"},{"text":")","skip":true}]}}]}});
    let docs = HashMap::from([(doc.id, doc)]);
    let s = Suggestion::parse(42, q, &result, &docs).unwrap();
    assert_eq!(
        s.show(),
        (
            "winc/setEditSuggestion",
            json!({
                "document":7,"revision":3,"range":{"start":at(1,3),"end":at(1,3)},"text":"123"
            })
        )
    );
    assert_eq!(s.shown().0, "textDocument/didShowInlineEdit");
    assert_eq!(s.shown().1["viewKind"], "inlineDiff");
}

#[test]
fn native_edit_can_span_unchanged_text_in_a_caret_layout() {
    let mut doc = sample("f(x)");
    doc.synced = true;
    let q = query(&doc, at(1, 3));
    let item = json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":4}},
        "text":"f(&x);","ghostTextLayout":{"segments":[{"text":"&"},{"text":"x)","skip":true},{"text":";"}]}});
    let result = json!({"suggestion":{"kind":"edit","presentation":"ghostText","target":doc.key(),"items":[item]}});
    let s = Suggestion::parse(42, q, &result, &HashMap::from([(doc.id, doc)])).unwrap();
    assert_eq!(
        s.show(),
        (
            "winc/setEditSuggestion",
            json!({
                "document":7,"revision":3,"range":{"start":at(1,3),"end":at(1,5)},"text":"&x);"
            })
        )
    );
    assert_eq!(s.shown().1["item"], item);
}

#[test]
fn bad_or_ambiguous_suggestions_never_apply() {
    let mut doc = sample("🙂abc");
    doc.synced = true;
    let q = query(&doc, at(1, 2));
    let target = doc.key();
    let docs = HashMap::from([(doc.id, doc)]);
    let item = json!({"text":"ok","range":{"start":{"line":0,"character":2},"end":{"line":0,"character":3}}});
    let mut valid =
        json!({"suggestion":{"kind":"edit","presentation":"diff","target":target,"items":[item]}});
    let parse = |result: &Value| Suggestion::parse(42, q, result, &docs);
    assert!(parse(&valid).is_some());
    for text in [
        "\u{202e}fake",
        "\0",
        "\u{1b}]",
        "a",
        &"x".repeat(MAX_BYTES + 1),
    ] {
        let mut result = valid.clone();
        result["suggestion"]["items"][0]["text"] = json!(text);
        assert!(parse(&result).is_none());
    }
    for (field, value) in [
        ("kind", json!("futureKind")),
        ("presentation", json!("futureView")),
        ("items", json!([item, item])),
        ("target", json!({"uri":"file:///unknown.rs","version":3})),
    ] {
        let mut result = valid.clone();
        result["suggestion"][field] = value;
        assert!(parse(&result).is_none());
    }
    valid["suggestion"]["items"][0]["range"]["start"]["character"] = json!(1);
    assert!(parse(&valid).is_none());
}

fn replacement(old: &str, new: &str) -> Option<Suggestion> {
    let mut doc = sample(old);
    doc.synced = true;
    let q = query(&doc, at(1, 1));
    let n = doc.text.len_lines();
    let last = doc.line(n)?.len_utf16_cu();
    let result = json!({"suggestion":{"kind":"edit","presentation":"diff","target":doc.key(),
        "items":[{"range":{"start":{"line":0,"character":0},"end":{"line":n-1,"character":last}},
                  "text":new}]}});
    Suggestion::parse(1, q, &result, &HashMap::from([(doc.id, doc)]))
}

#[test]
fn native_deletion_is_an_empty_replacement_not_a_clear() {
    let s = replacement("🎮abc\r\nz", "🎮z").unwrap();
    assert_eq!(
        s.show(),
        (
            "winc/setEditSuggestion",
            json!({
                "document":7,"revision":3,"range":{"start":at(1,2),"end":at(2,1)},"text":""
            })
        )
    );
    assert!(replacement("a\r\nb", "a\nb").is_none());
}

#[test]
fn native_limits_count_utf8_and_physical_crlf_on_the_removed_side() {
    let exact = "😀".repeat(MAX_BYTES / 4);
    assert!(replacement(&exact, "x").is_some());
    assert!(replacement("x", &exact).is_some());
    assert!(replacement("x", &format!("{exact}!")).is_none());
    assert!(replacement(&format!("{exact}!"), "x").is_none());
    let half = "a".repeat(MAX_BYTES / 2 - 1);
    let exact = format!("{half}\r\n{half}");
    assert!(replacement(&exact, "").is_some());
    assert!(replacement(&format!("{exact}a"), "").is_none());
    // The outgoing text is normalized to LF before Winc checks it.
    assert!(replacement("", &format!("{exact}a")).is_some());
}

#[test]
fn both_native_line_limits_include_empty_final_lines() {
    let lines = "\n".repeat(MAX_LINES - 1);
    assert!(replacement("", &lines).is_some());
    assert!(replacement(&lines, "").is_some());
    let too_many = format!("{lines}\n");
    assert!(replacement("", &too_many).is_none());
    assert!(replacement(&too_many, "").is_none());
    // Unchanged context is absent from the range sent to Winc.
    let before = format!("{too_many}旧");
    let after = format!("{too_many}新");
    assert_eq!(replacement(&before, &after).unwrap().position(), at(65, 1));
}

#[test]
fn native_preview_rejects_overlong_lines_even_for_small_changes() {
    let full = "x".repeat(MAX_LINE_CHARS);
    assert!(replacement(&full, &format!("{full}y")).is_none());
    assert!(replacement(&full, &format!("y{full}")).is_none());
    assert!(replacement(&format!("{full}z"), &full).is_none());
    assert!(replacement(&full, &format!("{full}\nmore")).is_some());
    let joined = format!("{}\na", full);
    assert!(replacement(&joined, &format!("{full}a")).is_none());
}
