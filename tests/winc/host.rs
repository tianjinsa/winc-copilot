//! Compiled as a test module in a disposable copy of Winc's code plugin host.
//! Feed the plugin's real notification through Winc's decoder and key handler.
use super::*;
use std::io::Read;
use winc_core::{LineEnding, Selection};
use winc_editor::{Command, Document};
use winit::keyboard::{Key, NamedKey};

#[test]
fn replay_copilot_suggestion() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let case = Json::parse(&input).unwrap();
    let snapshot = case.get("doc").unwrap();
    let number = |key| snapshot.get(key).unwrap().as_number().unwrap() as u64;
    let text = snapshot.get("text").unwrap().as_str().unwrap();
    let caret = &snapshot.get("selections").unwrap().as_array().unwrap()[0];
    let at = messages::position(caret.get("start")).unwrap();
    let mut doc = Document::from_text(DocumentId(number("document")), text);
    doc.selection = Selection::point(editor::offset(doc.text(), at).unwrap());
    doc.revision = number("revision");
    if text.contains("\r\n") {
        doc.line_ending = LineEnding::CrLf;
    }

    let plugin = "copilot-suggestions";
    let mut app = App::for_test(Editor::default(), Config::default());
    app.plugins = Some(Box::default());
    app.code_fake_start(plugin, "test");
    app.code_fake_grants(plugin, &[Permission::Edit]);
    app.editor.insert_document(doc);
    app.focus = Focus::Editor;
    let vim = snapshot
        .get("vim")
        .and_then(|v| v.get("mode"))
        .and_then(Json::as_str);
    if vim == Some("normal") {
        app.config.vim_enabled = Some(true);
        app.vim_apply_config();
        assert!(app.vim_normal_idle());
    }
    app.layout.text.h = app.fonts.line_height * 20.0;
    app.code_message(plugin, &case.get("message").unwrap().compact());
    let doc = app.editor.active().unwrap();
    let start = doc
        .edit_suggestion()
        .expect("Winc rejected the edit")
        .range
        .start;
    assert_eq!(doc.text().rope().unwrap().to_string(), text);
    let tab = Key::Named(NamedKey::Tab);
    let escape = Key::Named(NamedKey::Escape);
    if let Some(clear) = case.get("clear") {
        app.code_message(plugin, &clear.compact());
        assert!(app.editor.active().unwrap().edit_suggestion().is_none());
        assert!(!app.ghost_key(&tab));
        assert!(!app.ghost_key(&escape));
        assert_eq!(
            app.editor
                .active()
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            text
        );
        return;
    }
    if case.get("away").and_then(Json::as_bool) == Some(true) {
        assert!(app.edit_suggestion_away().is_some());
        assert!(app.ghost_key(&tab));
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.revision, number("revision"));
        assert_eq!(doc.selection.head, start);
        assert_eq!(doc.text().rope().unwrap().to_string(), text);
        assert!(app.edit_suggestion_away().is_none());
    }
    let before = app.editor.active().unwrap().selection;
    let dismissed = case.get("dismissed").and_then(Json::as_str);
    if dismissed == Some("stale") {
        app.editor.active_mut().unwrap().revision += 1;
        app.sweep_ghost_text();
    } else if dismissed == Some("replaced") {
        let other = "other-suggestions";
        app.code_fake_start(other, "other");
        app.code_fake_grants(other, &[Permission::Edit]);
        app.code_message(other, &case.get("message").unwrap().compact());
        assert_eq!(
            app.editor
                .active()
                .unwrap()
                .edit_suggestion()
                .unwrap()
                .plugin,
            other
        );
        app.forget_code_ghost(Some(other));
    } else if let Some(expected) = case.get("expected").and_then(Json::as_str) {
        assert!(app.ghost_key(&tab));
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), expected);
        let after = doc.selection;
        app.run(Command::Undo);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), text);
        assert_eq!(doc.selection, before);
        assert!(doc.history_transaction(&Command::Undo).is_none());
        app.run(Command::Redo);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), expected);
        assert_eq!(doc.selection, after);
    } else {
        // Vim still receives Escape after the suggestion is dismissed.
        assert_eq!(app.ghost_key(&escape), vim != Some("normal"));
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.revision, number("revision"));
        assert_eq!(doc.text().rope().unwrap().to_string(), text);
    }
    assert!(app.editor.active().unwrap().edit_suggestion().is_none());
    assert!(!app.ghost_key(&tab));
    let events: Vec<_> = app
        .code_fake_sent(plugin)
        .into_iter()
        .filter(|s| s.contains("winc/editSuggestion"))
        .collect();
    assert_eq!(events.len(), 1);
    println!("WINC_EVENT={}", events[0]);
}

// Supply a real pipe peer instead of a window event proxy. Winc performs
// initialization, document tracking, request handling and preview lifecycle.
#[test]
fn copilot_process_roundtrip() {
    const ID: &str = "copilot-suggestions";
    fn pump(app: &mut App, ready: impl Fn(&App) -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !ready(app) {
            app.code_wake(ID);
            app.code_tick(Instant::now());
            assert!(
                Instant::now() < until,
                "Timed out, status {:?}",
                app.code_status_items(false).collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let case = Json::parse(&input).unwrap();
    let field = |name| case.get(name).unwrap().as_str().unwrap();
    let mut doc = Document::open(DocumentId(55), field("path").into()).unwrap();
    let original = doc.text().rope().unwrap().to_string();
    doc.selection = Selection::point(doc.text().line_start(5) + 9);
    let mut app = App::for_test(Editor::default(), Config::default());
    app.plugins = Some(Box::default());
    app.editor.insert_document(doc);
    let origin = case.get("origin").and_then(Json::as_str);
    let away = case.get("away").and_then(Json::as_bool) == Some(true);
    if let Some(path) = origin {
        app.editor
            .insert_document(Document::open(DocumentId(56), path.into()).unwrap());
    }
    app.focus = Focus::Editor;
    app.layout.text.h = app.fonts.line_height * if away { 6.0 } else { 24.0 };
    app.code_fake_start(ID, "test");
    app.code_fake_starting(ID);
    app.code_fake_grants(ID, &[Permission::AllFiles, Permission::Edit]);
    app.code_fake_plugin(ID).unwrap().settings = case.get("settings").unwrap().clone();
    app.code_fake_documents(ID, &["*"]);
    let source = app.plugins.as_ref().unwrap().code.source.clone();
    let peer = Peer::start_with(
        Launch::Command(std::process::Command::new(field("binary"))),
        messages::MAX_MESSAGE,
        move |body| messages::decode(body, &source),
        || {},
    )
    .unwrap();
    let exited = peer.exit_handle();
    let process = app.code_process_mut(ID).unwrap();
    let generation = process.generation;
    process.launch = Some(Arc::new(LaunchResult::from(Ok(peer))));
    app.code_started(CodeStarted {
        plugin: ID.into(),
        generation,
    });
    pump(&mut app, |app| {
        app.code_status_items(false)
            .any(|(_, text)| text.contains("就绪"))
    });

    let keys: &[_] = if origin.is_some() || away {
        &[NamedKey::Tab]
    } else {
        &[NamedKey::Escape, NamedKey::Tab]
    };
    for &key in keys {
        if origin.is_some() {
            app.run(Command::Insert("static ".into()));
            let link = |app: &App| {
                app.code_status_items(false)
                    .find(|(_, text)| text.contains("nes-preview.cpp:9"))
                    .map(|(serial, _)| serial)
            };
            pump(&mut app, |app| link(app).is_some());
            assert_eq!(app.editor.active().unwrap().id, DocumentId(56));
            assert!(
                app.editor
                    .documents
                    .iter()
                    .all(|d| d.edit_suggestion().is_none())
            );
            app.code_status_clicked(link(&app).unwrap());
        } else {
            app.code_interacted(ID);
            app.code_send(ID, "winc/action", params([("action", "next")]));
        }
        pump(&mut app, |app| {
            app.editor.active().unwrap().edit_suggestion().is_some()
        });
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.id, DocumentId(55));
        if origin.is_some() {
            assert_eq!(doc.selection.head, doc.text().line_start(8) + 10);
            assert!(
                !app.code_status_items(false)
                    .any(|(_, text)| text.contains("nes-preview.cpp:9"))
            );
        }
        assert_eq!(doc.edit_suggestion().unwrap().text, "make_tmp");
        assert_eq!(doc.text().rope().unwrap().to_string(), original);
        if away {
            let revision = doc.revision;
            assert!(app.edit_suggestion_away().is_some());
            assert!(app.ghost_key(&Key::Named(NamedKey::Tab)));
            // Keep the peer running past both selection coalescing and
            // caret-move debounce, as a user reading the diff would do.
            let revealed = Instant::now();
            pump(&mut app, |_| {
                revealed.elapsed() >= Duration::from_millis(650)
            });
            let doc = app.editor.active().unwrap();
            assert_eq!(doc.revision, revision);
            assert_eq!(doc.selection.head, doc.text().line_start(8) + 10);
            assert_eq!(doc.edit_suggestion().unwrap().text, "make_tmp");
            assert_eq!(doc.text().rope().unwrap().to_string(), original);
            assert!(app.edit_suggestion_away().is_none());
        }
        assert!(app.ghost_key(&Key::Named(key)));
        let doc = app.editor.active().unwrap();
        assert!(doc.edit_suggestion().is_none());
        let text = doc.text().rope().unwrap().to_string();
        if key == NamedKey::Escape {
            assert_eq!(text, original);
        } else {
            assert_eq!(text, original.replace("asdsf", "make_tmp"));
            app.run(Command::Undo);
            assert_eq!(
                app.editor
                    .active()
                    .unwrap()
                    .text()
                    .rope()
                    .unwrap()
                    .to_string(),
                original
            );
        }
    }
    if origin.is_some() {
        let source = app.editor.document(DocumentId(56)).unwrap();
        assert_eq!(
            source.text().rope().unwrap().to_string(),
            "static int make_tmp = 0;\n"
        );
    }
    app.code_send(ID, "winc/exit", Json::Null);
    assert!(exited.wait(Duration::from_secs(3)));
}
