use super::*;
use crate::agent::link::LinkClient;
use serde_json::json;

fn link_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("drift-ui-link-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Run frames until the assistant's thread is done with its calls.
fn serve_until_done<T>(
    h: &mut Harness<'static, DriftApp>,
    assistant: std::thread::JoinHandle<T>,
) -> T {
    for _ in 0..2000 {
        if assistant.is_finished() {
            break;
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assistant.join().expect("the assistant's calls")
}

#[test]
fn an_assistant_draws_in_the_open_window_through_the_link() {
    let Some(mut h) = harness() else { return };
    let dir = link_dir("draw");
    {
        let app = h.state_mut();
        app.link.dir = Some(dir.clone());
        app.ai_link = true;
    }
    h.run();
    assert_eq!(
        crate::agent::link::find(&dir).len(),
        1,
        "the window offers its link"
    );
    let d = dir.clone();
    let assistant = std::thread::spawn(move || {
        let mut c = LinkClient::connect(&d).expect("connect");
        let made = c
            .call(
                "add_geometry",
                &json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 4000, "height": 3000 }] }),
                None,
            )
            .expect("call");
        let picture = c
            .call("render", &json!({ "width": 300 }), None)
            .expect("call");
        (made, picture, c)
    });
    let (made, picture, mut client) = serve_until_done(&mut h, assistant);
    assert!(!made.is_error, "{}", made.json);
    assert!(picture.image.is_some_and(|png| png.starts_with(b"\x89PNG")));
    {
        let app = h.state_mut();
        let lines = app
            .drawing
            .editor
            .doc
            .iter()
            .filter(|(_, e)| matches!(e.kind, drift_core::EntityKind::Line { .. }))
            .count();
        assert_eq!(lines, 4, "the rectangle is in the window's drawing");
        assert_eq!(
            app.drawing.editor.selection.len(),
            4,
            "and picked, so it shows"
        );
        assert_eq!(
            app.drawing.editor.history.undo_label(),
            Some("Assistant: add geometry")
        );
        assert_eq!(app.link.server.as_ref().map(|s| s.connected()), Some(1));
        // The user undoes it like any edit of their own.
        assert!(app.drawing.editor.undo());
        assert!(app.drawing.editor.doc.is_empty());
    }
    // Turning the link off closes it: the assistant's next call fails, and the file goes.
    h.state_mut().ai_link = false;
    h.run();
    assert!(crate::agent::link::find(&dir).is_empty());
    assert!(client.call("analyze", &json!({}), None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_assistant_saves_and_opens_through_the_window() {
    let Some(mut h) = harness() else { return };
    let dir = link_dir("files");
    {
        let app = h.state_mut();
        app.link.dir = Some(dir.clone());
        app.ai_link = true;
    }
    h.run();
    let d = dir.clone();
    let assistant = std::thread::spawn(move || {
        let mut c = LinkClient::connect(&d).expect("connect");
        let root = Some(d.as_path());
        let a = c.call(
            "add_geometry",
            &json!({ "items": [{ "type": "circle", "center": [0, 0], "radius": 500 }] }),
            root,
        );
        let saved = c.call("save_drawing", &json!({ "path": "disc.drift" }), root);
        // A new drawing, in a tab of its own, and back to the saved one, still open.
        let new = c.call("new_drawing", &json!({}), root);
        let opened = c.call("open_drawing", &json!({ "path": "disc.drift" }), root);
        let outside = c.call(
            "save_drawing",
            &json!({ "path": "../elsewhere.drift" }),
            root,
        );
        [a, saved, new, opened, outside].map(|r| r.expect("call"))
    });
    let [a, saved, new, opened, outside] = serve_until_done(&mut h, assistant);
    for r in [&a, &saved, &new, &opened] {
        assert!(!r.is_error, "{}", r.json);
    }
    assert!(
        outside.is_error,
        "the server's root folder holds in the window too"
    );
    let app = h.state_mut();
    assert_eq!(app.drawing.file.name, "disc.drift");
    assert!(!app.is_dirty(), "the opened drawing is clean");
    assert_eq!(app.drawing_count(), 2, "disc.drift isn't open twice");
    assert_eq!(
        app.drawing
            .editor
            .doc
            .iter()
            .filter(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
            .count(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_assistant_runs_a_script_in_the_open_window() {
    let Some(mut h) = harness() else { return };
    let dir = link_dir("script");
    {
        let app = h.state_mut();
        app.link.dir = Some(dir.clone());
        app.ai_link = true;
    }
    h.run();
    let d = dir.clone();
    let script = r#"let W = 3.6 m
let T = 200
grid cols A..C spacing W + T, 2400 + T length 7.5 m at -100,-1.4 m fixed
room bed W x 1.25*W at 0,0 walls T fixed
room bath 2400 x 3 m right of bed walls T
door d1 900 in bed.south centred
window w1 1200 in bed.north offset 600 from bed.nw
door d2 800 in bath.north offset 300 from bath.ne
label bed "Bedroom" height 250
label bath "Bath" height 250
hatch bed.walls ANSI31
hatch bath.walls ANSI31"#;
    let assistant = std::thread::spawn(move || {
        let mut c = LinkClient::connect(&d).expect("connect");
        c.call("run_script", &json!({ "script": script }), None)
            .expect("call")
    });
    let out = serve_until_done(&mut h, assistant);
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(out.json["sketch"]["fully_defined"], true, "{}", out.json);
    {
        let app = h.state_mut();
        assert_eq!(
            app.drawing.editor.history.undo_label(),
            Some("Assistant: script"),
            "the whole script is one step in the window's history"
        );
        assert_eq!(app.drawing.editor.history.undo_depth(), 1);
        let over = app.drawing.editor.overlapping();
        let desc: Vec<String> = over
            .iter()
            .map(|id| {
                format!(
                    "{id} {:?} {:?}",
                    app.drawing.editor.doc.get(*id).map(|e| e.style),
                    app.drawing.editor.doc.shape(*id)
                )
            })
            .collect();
        assert!(over.is_empty(), "no curve lies on another: {desc:?}");
        app.drawing.editor.selection.clear();
        app.drawing.view.fit_target = Some(app.fit_bounds());
    }
    h.run();
    save_png("drift_live_script.png", &mut h);
    // Change the width from outside: the door stays centred, the bath moves along.
    let d = dir.clone();
    let assistant = std::thread::spawn(move || {
        let mut c = LinkClient::connect(&d).expect("connect");
        c.call("run_script", &json!({ "script": "let W = 4.4 m" }), None)
            .expect("call")
    });
    let out = serve_until_done(&mut h, assistant);
    assert_eq!(out.json["sketch"]["fully_defined"], true, "{}", out.json);
    {
        let app = h.state_mut();
        app.drawing.editor.selection.clear();
        app.drawing.view.fit_target = Some(app.fit_bounds());
    }
    h.run();
    save_png("drift_live_script_wider.png", &mut h);
    // One undo takes the change back.
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Assistant: script")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preferences_show_the_server_and_copy_its_config() {
    let Some(mut h) = harness() else { return };
    let dir = link_dir("prefs");
    let server = dir.join(format!("drift-mcp{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&server, b"").unwrap();
    h.state_mut().link.mcp_server = Some(server.clone());
    h.state_mut().show_settings = true;
    h.run();
    h.run();
    // Under Labs.
    h.get_by_label("Experimental").click();
    h.run();
    h.run();
    let shown = server.to_string_lossy().into_owned();
    assert!(
        h.query_by_label(&shown).is_some(),
        "the server's path is shown"
    );
    save_png("drift_ui_preferences_ai.png", &mut h);
    h.get_by_label("Copy Claude Desktop config").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
    let config: serde_json::Value =
        serde_json::from_str(&copied.expect("the config was copied")).unwrap();
    let command = config["mcpServers"]["drift"]["command"].as_str().unwrap();
    assert_eq!(std::path::Path::new(command), server);
    // Not installed: it says so instead.
    std::fs::remove_file(&server).unwrap();
    h.run();
    assert!(h.query_by_label("Copy Claude Desktop config").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------
// The link and the tabs (#766): it follows the drawing in front, and says so when that changes.

/// The window with its link on, and an assistant connected.
fn linked(name: &str) -> Option<(Harness<'static, DriftApp>, LinkClient, std::path::PathBuf)> {
    let mut h = harness()?;
    let dir = link_dir(name);
    h.state_mut().link.dir = Some(dir.clone());
    h.state_mut().ai_link = true;
    h.run();
    let client = connect(&mut h, &dir);
    Some((h, client, dir))
}

fn connect(h: &mut Harness<'static, DriftApp>, dir: &std::path::Path) -> LinkClient {
    let d = dir.to_owned();
    serve_until_done(
        h,
        std::thread::spawn(move || LinkClient::connect(&d).expect("connect")),
    )
}

/// One call, made while the window runs its frames.
fn call(
    h: &mut Harness<'static, DriftApp>,
    client: &mut LinkClient,
    tool: &'static str,
    args: serde_json::Value,
) -> crate::agent::ToolOutput {
    std::thread::scope(|s| {
        let calling = s.spawn(|| client.call(tool, &args, None).expect("call"));
        for _ in 0..2000 {
            if calling.is_finished() {
                break;
            }
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        calling.join().expect("the assistant's call")
    })
}

fn circle() -> serde_json::Value {
    json!({ "items": [{ "type": "circle", "center": [0, 0], "radius": 500 }] })
}

/// How many circles each open drawing has, in the order of the tabs.
fn circles(h: &Harness<'static, DriftApp>) -> Vec<usize> {
    let app = h.state();
    (0..app.drawing_count())
        .map(|i| {
            let doc = &app.tab(i).unwrap().editor.doc;
            doc.iter()
                .filter(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
                .count()
        })
        .collect()
}

/// The user's File → New.
fn user_new(h: &mut Harness<'static, DriftApp>) {
    h.state_mut().request(crate::Pending::New);
    h.run_steps(2);
}

/// The call was refused because the user switched to the drawing called `name`.
fn assert_told(out: &crate::agent::ToolOutput, name: &str) {
    let error = out.json["error"].as_str().unwrap_or_default();
    assert!(
        out.is_error && error.contains(&format!("the user switched to {name}")),
        "{}",
        out.json
    );
}

fn assert_ran(out: &crate::agent::ToolOutput, name: &str) {
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(out.json["drawing"], name, "{}", out.json);
}

#[test]
fn a_call_after_the_user_switches_drawings_is_refused_once() {
    let Some((mut h, mut c, dir)) = linked("switch") else {
        return;
    };
    h.state_mut().drawing.file.name = "A.drift".into();
    // The first call of a connection is no switch, nor is there one between these.
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, "A.drift");
    assert_ran(&call(&mut h, &mut c, "analyze", json!({})), "A.drift");
    user_new(&mut h);
    h.state_mut().drawing.file.name = "B.drift".into();
    let steps = |h: &Harness<'static, DriftApp>| -> Vec<u64> {
        let app = h.state();
        (0..app.drawing_count())
            .map(|i| app.tab(i).unwrap().editor.history.recorded())
            .collect()
    };
    let before = steps(&h);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_told(&out, "B.drift");
    assert_eq!(circles(&h), [1, 0], "neither drawing was changed");
    assert_eq!(steps(&h), before);
    // Told, it calls again and is on that drawing from then on.
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, "B.drift");
    assert_eq!(circles(&h), [1, 1]);
    // Ctrl+Tab back: reading is refused too, as what it read would feed the next edit.
    h.key_press_modifiers(EguiModifiers::CTRL, Key::Tab);
    h.run_steps(2);
    let out = call(&mut h, &mut c, "drawing_info", json!({}));
    assert_told(&out, "A.drift");
    let out = call(&mut h, &mut c, "drawing_info", json!({}));
    assert_ran(&out, "A.drift");
    // A call that fails on its drawing names it as well.
    let out = call(&mut h, &mut c, "delete", json!({ "ids": ["e999"] }));
    assert!(out.is_error);
    assert_eq!(out.json["drawing"], "A.drift");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Drawings are told apart by which they are, not by name: two can have the same one, and a
/// Save As changes it.
#[test]
fn the_link_tells_drawings_apart_whatever_they_are_called() {
    let Some((mut h, mut c, dir)) = linked("names") else {
        return;
    };
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, crate::UNTITLED);
    user_new(&mut h);
    assert_eq!(h.state().drawing.file.name, crate::UNTITLED);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_told(&out, crate::UNTITLED);
    assert_eq!(circles(&h), [1, 0]);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, crate::UNTITLED);
    assert_eq!(circles(&h), [1, 1]);
    // The assistant's own save under a new name, then the user's.
    let path = dir.join("disc.drift");
    let out = call(&mut h, &mut c, "save_drawing", json!({ "path": path }));
    assert_ran(&out, "disc.drift");
    assert_ran(&call(&mut h, &mut c, "analyze", json!({})), "disc.drift");
    h.state_mut().save();
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "renamed.drift".into(),
        path: Some(dir.join("renamed.drift")),
    });
    h.run_steps(2);
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert_ran(&out, "renamed.drift");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_call_after_its_drawing_was_closed_is_refused() {
    let Some((mut h, mut c, dir)) = linked("closed") else {
        return;
    };
    h.state_mut().drawing.file.name = "First.drift".into();
    assert_ran(
        &call(&mut h, &mut c, "add_geometry", circle()),
        "First.drift",
    );
    user_new(&mut h);
    h.state_mut().drawing.file.name = "Second.drift".into();
    assert_told(&call(&mut h, &mut c, "analyze", json!({})), "Second.drift");
    let id = h.state().drawing.id;
    h.state_mut().close_drawing(id);
    h.run_steps(2);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_told(&out, "First.drift");
    assert_eq!(circles(&h), [1]);
    // The last drawing closed leaves a new one: another drawing, too.
    let id = h.state().drawing.id;
    h.state_mut().close_drawing(id);
    h.run_steps(2);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_told(&out, crate::UNTITLED);
    assert_eq!(circles(&h), [0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawing the assistant starts or opens gets a tab of its own: the user's stays, with what
/// isn't saved in it, and the assistant isn't told of a switch it made itself.
#[test]
fn an_assistants_new_drawing_gets_a_tab_and_leaves_the_users() {
    let Some((mut h, mut c, dir)) = linked("own") else {
        return;
    };
    let path = dir.join("disc.drift");
    let doc = drift_core::demo::mounting_plate();
    std::fs::write(&path, drift_io::save(&doc, &Default::default())).unwrap();
    h.state_mut().drawing.file.name = "Mine.drift".into();
    call(&mut h, &mut c, "add_geometry", circle());
    let mine = {
        let app = h.state();
        assert!(app.is_dirty());
        let d = &app.drawing;
        (
            d.id,
            d.editor.doc.revision(),
            d.editor.history.recorded(),
            d.editor.selection.clone(),
        )
    };
    let out = call(&mut h, &mut c, "new_drawing", json!({ "units": "m" }));
    assert_ran(&out, crate::UNTITLED);
    let users = |h: &Harness<'static, DriftApp>| {
        let d = h.state().tab(0).unwrap();
        assert!(d.is_dirty(), "its changes are still unsaved");
        (
            d.id,
            d.editor.doc.revision(),
            d.editor.history.recorded(),
            d.editor.selection.clone(),
        )
    };
    assert_eq!(h.state().drawing_count(), 2);
    assert_eq!(h.state().front, 1);
    assert!(!h.state().is_dirty());
    assert_eq!(users(&h), mine);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, crate::UNTITLED);
    assert_eq!(circles(&h), [1, 1]);
    // Opening a file: the same, from a drawing with unsaved changes.
    let out = call(&mut h, &mut c, "open_drawing", json!({ "path": path }));
    assert_ran(&out, "disc.drift");
    assert_eq!(h.state().drawing_count(), 3);
    assert_eq!(users(&h), mine);
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert_ran(&out, "disc.drift");
    let drawn = circles(&h)[2];
    // One that is open already comes to the front as it is, unsaved changes and all.
    call(&mut h, &mut c, "new_drawing", json!({}));
    let out = call(&mut h, &mut c, "open_drawing", json!({ "path": path }));
    assert_ran(&out, "disc.drift");
    assert_eq!(out.json["entities"]["circle"], drawn, "{}", out.json);
    assert!(out.json["opened"].is_string() && out.json["notes"].is_array());
    assert_eq!(h.state().front, 2);
    assert!(h.state().is_dirty());
    assert_ran(&call(&mut h, &mut c, "analyze", json!({})), "disc.drift");
    // One that can't be opened changes nothing.
    let count = h.state().drawing_count();
    let gone = json!({ "path": dir.join("gone.drift") });
    let out = call(&mut h, &mut c, "open_drawing", gone);
    assert!(out.is_error);
    assert_eq!(out.json["drawing"], "disc.drift");
    assert_eq!(h.state().drawing_count(), count);
    assert_eq!(users(&h), mine);
    let _ = std::fs::remove_dir_all(&dir);
}

/// While Drift asks about the drawing in front, no other takes its place under the question.
#[test]
fn an_assistant_opens_nothing_under_a_question() {
    let Some((mut h, mut c, dir)) = linked("question") else {
        return;
    };
    call(&mut h, &mut c, "add_geometry", circle());
    let id = h.state().drawing.id;
    h.state_mut().request(crate::Pending::Close(id));
    h.run_steps(2);
    let out = call(&mut h, &mut c, "new_drawing", json!({}));
    assert!(out.is_error, "{}", out.json);
    assert_eq!(h.state().drawing.id, id);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_ran(
        &call(&mut h, &mut c, "new_drawing", json!({})),
        crate::UNTITLED,
    );
    assert_eq!(circles(&h), [1, 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each connection keeps to its own drawing: telling one assistant of a switch doesn't tell
/// another. Where the window is now can be asked without a call.
#[test]
fn each_assistant_is_told_of_a_switch() {
    let Some((mut h, mut a, dir)) = linked("two") else {
        return;
    };
    let mut b = connect(&mut h, &dir);
    h.state_mut().drawing.file.name = "One.drift".into();
    call(&mut h, &mut a, "add_geometry", circle());
    call(&mut h, &mut b, "analyze", json!({}));
    assert_eq!(a.front(), "One.drift");
    user_new(&mut h);
    h.state_mut().drawing.file.name = "Two.drift".into();
    h.run_steps(2);
    assert_eq!(a.front(), "Two.drift", "though it connected before");
    assert_told(&call(&mut h, &mut a, "analyze", json!({})), "Two.drift");
    assert_ran(&call(&mut h, &mut a, "analyze", json!({})), "Two.drift");
    assert_told(&call(&mut h, &mut b, "analyze", json!({})), "Two.drift");
    // One that connects now starts here.
    let mut c = connect(&mut h, &dir);
    assert_ran(&call(&mut h, &mut c, "analyze", json!({})), "Two.drift");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The assistant's opens and saves and the user's are of one drawing: what something else has
/// written to the file since is told by both, and what either wrote is asked about by neither.
#[test]
fn an_assistant_and_the_user_know_the_same_version_of_the_file() {
    let Some((mut h, mut client, dir)) = linked("version") else {
        return;
    };
    let file = dir.join("Plan.drift");
    let path = file.to_string_lossy().into_owned();
    let changed_elsewhere = || {
        std::fs::write(
            &file,
            drift_io::save(&drift_core::Document::new(), &Default::default()),
        )
        .unwrap();
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
            .unwrap();
    };
    let user_saves = |h: &mut Harness<'static, DriftApp>| {
        h.state_mut().save();
        h.run_steps(2);
        let asked = h.state_mut().drawing.changed_save.take().is_some();
        h.run_steps(1);
        asked
    };
    // Saved by the assistant, then by the user.
    let out = call(&mut h, &mut client, "add_geometry", circle());
    assert!(!out.is_error, "{}", out.json);
    let out = call(&mut h, &mut client, "save_drawing", json!({ "path": path }));
    assert!(!out.is_error, "{}", out.json);
    assert!(h.state().drawing.file.version.time.is_some());
    assert!(!user_saves(&mut h));
    // Changed elsewhere: the user is asked, and the assistant refused.
    changed_elsewhere();
    assert!(user_saves(&mut h));
    let out = call(&mut h, &mut client, "save_drawing", json!({}));
    assert!(out.is_error && out.json.to_string().contains("Something else has changed"));
    let out = call(
        &mut h,
        &mut client,
        "save_drawing",
        json!({ "anyway": true }),
    );
    assert!(!out.is_error, "{}", out.json);
    assert!(!user_saves(&mut h));
    // Opened by the assistant, then changed elsewhere.
    let id = h.state().drawing.id;
    h.state_mut().close_drawing(id);
    let mut client = connect(&mut h, &dir);
    let out = call(&mut h, &mut client, "open_drawing", json!({ "path": path }));
    assert!(!out.is_error, "{}", out.json);
    assert!(!user_saves(&mut h));
    changed_elsewhere();
    assert!(user_saves(&mut h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// AI Assist in the Reduce to outline panel: the request waits for the assistant's next
/// call on the drawing, goes with that answer once, and the user gets words to paste.
#[test]
fn ai_assist_hands_a_clean_up_to_the_assistant() {
    let Some((mut h, mut client, dir)) = linked("assist") else {
        return;
    };
    // A plate with a small square on it: reduced to outline, the square goes.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    for (x, y, w, t) in [(0.0, 0.0, 200.0, 100.0), (50.0, 50.0, 10.0, 10.0)] {
        let c = [(x, y), (x + w, y), (x + w, y + t), (x, y + t)];
        for k in 0..4 {
            let (a, b): ((f64, f64), (f64, f64)) = (c[k], c[(k + 1) % 4]);
            let (a, b) = (
                ed.doc.add_point(drift_core::DVec2::new(a.0, a.1)),
                ed.doc.add_point(drift_core::DVec2::new(b.0, b.1)),
            );
            ed.doc.add_line(a, b).unwrap();
        }
    }
    assert!(ed.commit_import("Import"));
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::ZoomToFit);
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::ReduceToOutline);
    h.run();
    h.get_by_label("AI Assist").click();
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.starts_with("AI Assist: the request is on the clipboard")),
        "{status:?}"
    );
    // The assistant's next call, whatever it is, carries the request; the one after doesn't.
    let out = call(&mut h, &mut client, "drawing_info", json!({}));
    let asked = &out.json["ai_assist"];
    assert_eq!(asked["ran"], "Reduce to outline", "{}", out.json);
    assert_eq!(asked["of"], "the whole drawing");
    assert_eq!(asked["curves"], 4);
    assert_eq!(asked["ids"].as_array().map(Vec::len), Some(4));
    assert_eq!(asked["with"]["detail"], drift_edit::outline::DETAIL);
    assert!(
        asked["it_did"]
            .as_str()
            .unwrap()
            .contains("4 curves removed"),
        "{asked}"
    );
    let out = call(&mut h, &mut client, "drawing_info", json!({}));
    assert!(out.json.get("ai_assist").is_none(), "{}", out.json);
    let _ = std::fs::remove_dir_all(dir);
}
