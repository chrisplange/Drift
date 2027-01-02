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

// ---------------------------------------------------------------------------------------------
// What the user is doing (#1066).

fn context(h: &mut Harness<'static, DriftApp>, client: &mut LinkClient) -> serde_json::Value {
    let out = call(h, client, "user_context", json!({}));
    assert!(!out.is_error, "{}", out.json);
    out.json
}

/// The user draws a line, as one step of their own.
fn user_line(h: &mut Harness<'static, DriftApp>, y: f64) -> drift_core::EntityId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(DVec2::new(0.0, y));
    let b = ed.doc.add_point(DVec2::new(1000.0, y));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    h.run_steps(2);
    line
}

#[test]
fn an_assistant_sees_what_the_user_has_picked_and_is_looking_at() {
    let Some((mut h, mut c, dir)) = linked("context") else {
        return;
    };
    let now = context(&mut h, &mut c);
    assert_eq!(now["selection"], "nothing");
    assert_eq!(now["tool"], "Select");
    let (a, b) = (user_line(&mut h, 0.0), user_line(&mut h, 500.0));
    {
        let app = h.state_mut();
        app.drawing.editor.selection = [a, b].into();
        app.drawing.view.camera.center = DVec2::new(500.0, 250.0);
    }
    h.run_steps(2);
    let (steps, revision) = {
        let ed = &h.state().drawing.editor;
        (ed.history.recorded(), ed.doc.revision())
    };
    let now = context(&mut h, &mut c);
    let ids = json!([a.to_string(), b.to_string()]);
    assert_eq!(now["selection"]["curves"], ids, "{now}");
    assert_eq!(now["selection"]["bounds"], json!([0.0, 0.0, 1000.0, 500.0]));
    assert_eq!(now["selection"]["described"][0]["length"], 1000.0);
    assert!(
        now["selection"].get("note").is_none(),
        "the user's own picks"
    );
    assert_eq!(now["view"]["shows"], "the model");
    let region: Vec<f64> = serde_json::from_value(now["view"]["region"].clone()).unwrap();
    // (The canvas as it is now: a panel that opened with the picks has changed its edges.)
    let map = h.state().canvas_map();
    let (lo, hi) = (
        map.to_world(map.rect.left_bottom()),
        map.to_world(map.rect.right_top()),
    );
    for (got, want) in region.iter().zip([lo.x, lo.y, hi.x, hi.y]) {
        assert!((got - want).abs() < 0.01, "{region:?} {lo} {hi}");
    }
    assert!(region[0] < region[2] && region[1] < region[3]);
    // It changed nothing, and the ids are good as they are.
    {
        let ed = &h.state().drawing.editor;
        assert_eq!(
            (ed.history.recorded(), ed.doc.revision()),
            (steps, revision)
        );
        assert_eq!(ed.selection, [a, b].into());
    }
    let out = call(
        &mut h,
        &mut c,
        "add_relations",
        json!({ "relations": [{ "type": "equal", "a": ids[0], "b": ids[1] }] }),
    );
    assert!(!out.is_error, "{}", out.json);
    // What a call leaves picked isn't the user's.
    call(&mut h, &mut c, "add_geometry", circle());
    assert!(context(&mut h, &mut c)["selection"]["note"].is_string());
    h.state_mut().drawing.editor.selection = [a].into();
    let now = context(&mut h, &mut c);
    assert_eq!(now["selection"]["curves"], json!([a.to_string()]));
    assert!(now["selection"].get("note").is_none());
    // A misspelled argument is refused, as with any tool.
    assert!(call(&mut h, &mut c, "user_context", json!({ "what": 1 })).is_error);
    // A sheet.
    {
        let app = h.state_mut();
        let sheet = app.fresh_sheet("Plan");
        let ed = &mut app.drawing.editor;
        ed.doc.begin();
        let id = ed.doc.add_sheet(sheet);
        ed.commit("Sheet");
        app.drawing.view.active_sheet = Some(id);
        app.drawing.view.sheet_preview = true;
    }
    h.run_steps(2);
    let now = context(&mut h, &mut c);
    assert_eq!(now["view"]["shows"], "a sheet", "{now}");
    assert_eq!(
        now["view"]["sheet"]["id"],
        now["changes"]["added"]["sheets"][0]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_assistant_is_told_once_what_the_user_changed() {
    let Some((mut h, mut c, dir)) = linked("changes") else {
        return;
    };
    let changes =
        |h: &mut Harness<'static, DriftApp>, c: &mut LinkClient| context(h, c)["changes"].clone();
    let none = |v: &serde_json::Value| {
        v["steps"] == json!([]) && v.get("undone").is_none() && v.get("added").is_none()
    };
    assert!(none(&changes(&mut h, &mut c)));
    // Its own steps are no news.
    let out = call(&mut h, &mut c, "add_geometry", circle());
    assert!(out.json.get("user_edits").is_none());
    assert!(none(&changes(&mut h, &mut c)));
    // The user's are, once, also when other calls come first; any reply hints at them.
    let line = user_line(&mut h, 0.0);
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert!(out.json["user_edits"].is_string(), "{}", out.json);
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert!(out.json.get("user_edits").is_none());
    let told = changes(&mut h, &mut c);
    assert_eq!(told["steps"], json!([{ "step": "Line", "by": "the user" }]));
    assert_eq!(told["added"], json!({ "curves": [line.to_string()] }));
    assert!(told.get("changed").is_none(), "{told}");
    assert!(none(&changes(&mut h, &mut c)));
    // A moved end is told by its line.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let end = ed.doc.get(line).unwrap().kind.points().next().unwrap();
        ed.doc.begin();
        ed.doc.set_point(end, DVec2::new(-50.0, 0.0)).unwrap();
        ed.commit("Move");
    }
    let told = changes(&mut h, &mut c);
    assert_eq!(told["changed"], json!({ "curves": [line.to_string()] }));
    // Undone and redone in between is nothing; undone is told, the assistant's own step too.
    assert!(h.state_mut().drawing.editor.undo());
    assert!(h.state_mut().drawing.editor.redo());
    assert!(none(&changes(&mut h, &mut c)));
    for _ in 0..3 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    let told = changes(&mut h, &mut c);
    assert_eq!(
        told["undone"],
        json!([
            { "step": "add geometry", "by": "you" },
            { "step": "Line", "by": "the user" },
            { "step": "Move", "by": "the user" },
        ])
    );
    // A call refused because a window is open in Drift loses nothing.
    user_line(&mut h, 200.0);
    h.state_mut().show_settings = true;
    assert!(call(&mut h, &mut c, "new_drawing", json!({})).is_error);
    h.state_mut().show_settings = false;
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert!(
        out.json["user_edits"].is_string(),
        "the hint waits: {}",
        out.json
    );
    let told = changes(&mut h, &mut c);
    assert_eq!(told["steps"], json!([{ "step": "Line", "by": "the user" }]));
    // Made and undone before it asked: it never was.
    user_line(&mut h, 100.0);
    call(&mut h, &mut c, "analyze", json!({}));
    assert!(h.state_mut().drawing.editor.undo());
    assert!(none(&changes(&mut h, &mut c)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_assistant_and_drawing_has_its_own_changes() {
    let Some((mut h, mut one, dir)) = linked("context-two") else {
        return;
    };
    let mut two = connect(&mut h, &dir);
    context(&mut h, &mut one);
    context(&mut h, &mut two);
    call(&mut h, &mut one, "add_geometry", circle());
    user_line(&mut h, 0.0);
    let user = json!({ "step": "Line", "by": "the user" });
    let steps = |v: serde_json::Value| v["changes"]["steps"].clone();
    assert_eq!(steps(context(&mut h, &mut one)), json!([user]));
    assert_eq!(
        steps(context(&mut h, &mut two)),
        json!([{ "step": "add geometry", "by": "another assistant" }, user])
    );
    // Another drawing: asking is answered at once, says so, and has no news of its own.
    user_new(&mut h);
    let now = context(&mut h, &mut one);
    assert!(now["switched"].is_string(), "{now}");
    assert_eq!(steps(now), json!([]));
    let out = call(&mut h, &mut one, "add_geometry", circle());
    assert!(!out.is_error, "told already: {}", out.json);
    // Back on the first one, what was done there meanwhile is still told.
    h.key_press_modifiers(EguiModifiers::CTRL, Key::Tab);
    h.run_steps(2);
    user_line(&mut h, 300.0);
    // (Refused for the switch, the hint comes with the next answer.)
    assert_told(
        &call(&mut h, &mut one, "analyze", json!({})),
        crate::UNTITLED,
    );
    let out = call(&mut h, &mut one, "analyze", json!({}));
    assert!(out.json["user_edits"].is_string(), "{}", out.json);
    assert_eq!(steps(context(&mut h, &mut one)), json!([user]));
    // What is known of a closed drawing, or to an assistant that has gone, is let go.
    drop(two);
    for _ in 0..100 {
        if h.state().link.server.as_ref().unwrap().connected() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    context(&mut h, &mut one);
    assert_eq!(h.state().link.known(), 2, "one assistant, two drawings");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Walls are told of without the faces and fills they make, when deleted too.
#[test]
fn what_walls_make_isnt_told_as_the_users() {
    let Some((mut h, mut c, dir)) = linked("context-walls") else {
        return;
    };
    let out = call(
        &mut h,
        &mut c,
        "add_walls",
        json!({ "walls": [{ "points": [[0, 0], [4000, 0], [4000, 3000]], "thickness": 200 }] }),
    );
    assert!(!out.is_error, "{}", out.json);
    context(&mut h, &mut c);
    {
        let ed = &mut h.state_mut().drawing.editor;
        let wall = ed.doc.walls().next().unwrap().0;
        assert_eq!(ed.selected_walls(), [wall].into(), "left picked");
        ed.delete_selection();
        assert!(ed.doc.is_empty(), "the wall and all of it is gone");
    }
    let now = context(&mut h, &mut c);
    let deleted = &now["changes"]["deleted"];
    assert_eq!(deleted["walls"].as_array().map(Vec::len), Some(1), "{now}");
    assert!(deleted.get("fills").is_none(), "{now}");
    let centre = deleted["curves"].as_array().map_or(0, Vec::len);
    assert!(centre <= 2, "only its centreline, if anything: {now}");
    // And undone, it is back, and no more.
    assert!(h.state_mut().drawing.editor.undo());
    let now = context(&mut h, &mut c);
    assert_eq!(now["changes"]["undone"].as_array().map(Vec::len), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What was picked or changed and has gone since isn't given; areas and lone points are.
#[test]
fn an_assistant_is_given_only_what_is_there() {
    let Some((mut h, mut c, dir)) = linked("context-gone") else {
        return;
    };
    context(&mut h, &mut c);
    let line = user_line(&mut h, 0.0);
    let point = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let point = ed.doc.add_point(DVec2::new(5.0, 900.0));
        ed.commit("Point");
        point
    };
    let out = call(
        &mut h,
        &mut c,
        "delete",
        json!({ "ids": [line.to_string()] }),
    );
    assert!(!out.is_error, "{}", out.json);
    let now = context(&mut h, &mut c);
    assert_eq!(
        now["changes"]["added"],
        json!({ "points": [point.to_string()] }),
        "{now}"
    );
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection.clear();
        ed.selected_region = Some(DVec2::new(10.0, 20.0));
        ed.selected_texts = [drift_core::TextId(999)].into();
        ed.doc.begin();
        ed.doc.delete([point]);
        ed.commit("Delete");
    }
    let now = context(&mut h, &mut c);
    assert_eq!(
        now["changes"]["deleted"],
        json!({ "points": [point.to_string()] })
    );
    assert!(now["selection"].get("texts").is_none(), "{now}");
    if h.state().drawing.editor.selected_region.is_some() {
        assert_eq!(now["selection"]["area"]["at"], json!([10.0, 20.0]));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Picks an assistant left are the user's once they pick anything else, even if they come
/// back to the same.
#[test]
fn picks_become_the_users_when_they_pick() {
    let Some((mut h, mut c, dir)) = linked("context-picks") else {
        return;
    };
    call(&mut h, &mut c, "add_geometry", circle());
    let note = |now: &serde_json::Value| now["selection"]["note"].is_string();
    assert!(note(&context(&mut h, &mut c)));
    let left = std::mem::take(&mut h.state_mut().drawing.editor.selection);
    h.run_steps(2);
    h.state_mut().drawing.editor.selection = left;
    h.run_steps(2);
    let now = context(&mut h, &mut c);
    assert!(
        !note(&now) && now["selection"]["curves"].is_array(),
        "{now}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A long list is its first ids and how many there are.
#[test]
fn a_long_list_of_changes_is_cut_short() {
    let Some((mut h, mut c, dir)) = linked("context-big") else {
        return;
    };
    context(&mut h, &mut c);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        for k in 0..300 {
            let y = f64::from(k) * 10.0;
            let a = ed.doc.add_point(DVec2::new(0.0, y));
            let b = ed.doc.add_point(DVec2::new(100.0, y));
            ed.doc.add_line(a, b).unwrap();
        }
        ed.commit("Import");
    }
    let now = context(&mut h, &mut c);
    let curves = &now["changes"]["added"]["curves"];
    assert_eq!(curves["count"], 300, "{curves}");
    assert_eq!(curves["first"].as_array().map(Vec::len), Some(200));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A script acts on what the user has picked (#683).
#[test]
fn an_assistants_script_takes_the_users_picks() {
    let Some((mut h, mut c, dir)) = linked("script-picks") else {
        return;
    };
    let (a, b) = (user_line(&mut h, 0.0), user_line(&mut h, 500.0));
    user_line(&mut h, 900.0);
    h.state_mut().drawing.editor.selection = [a, b].into();
    h.run_steps(2);
    let script =
        "if selection.count = 2\n  equal selection\nend\nfor l in selection\n  horizontal l\nend";
    let out = call(&mut h, &mut c, "run_script", json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    let ed = &mut h.state_mut().drawing.editor;
    assert!(ed.doc.constraints_on(a).count() >= 2 && ed.doc.constraints_on(b).count() >= 2);
    assert_eq!(ed.history.undo_label(), Some("Assistant: script"));
    // Trying a script, or one that fails, leaves the picks as they were, used up or not.
    ed.selection = [a, b].into();
    let using = "block Pair of selection";
    let failing = format!("{using}\nplace k Pair at 0,0 with Nothing = 3 mm");
    for args in [
        json!({ "script": using, "check": true }),
        json!({ "script": failing }),
    ] {
        call(&mut h, &mut c, "run_script", args);
        let ed = &h.state().drawing.editor;
        assert_eq!(ed.selection, [a, b].into());
        assert!(ed.doc.blocks().next().is_none(), "nothing was kept");
    }
    let parts = "line across from selection[1].start to selection[2].end\nfor l in selection\n  line up{l} from l.start to 0,9000\nend";
    let out = call(&mut h, &mut c, "run_script", json!({ "script": parts }));
    assert!(!out.is_error, "{}", out.json);
    h.state_mut().drawing.editor.selection = [a, b].into();
    // A statement beside the `use` put in for it is told of too.
    let arrays = "for i in 1..2\n  array k{i} of selection 3 by 0,i*3 m\nend";
    let out = call(&mut h, &mut c, "run_script", json!({ "script": arrays }));
    let lines = out.json["lines"].to_string();
    assert!(
        lines.contains("k1") && lines.contains("\"times\":2"),
        "{}",
        out.json
    );
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection.clear();
    h.run_steps(2);
    let out = call(
        &mut h,
        &mut c,
        "run_script",
        json!({ "script": "equal selection" }),
    );
    assert!(
        out.is_error && out.json.to_string().contains("ask the user"),
        "{}",
        out.json
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------
// Proposals (#1068).

/// What a proposal must leave as it was: the document's revision, steps, picks and curves.
fn state(
    h: &Harness<'static, DriftApp>,
) -> (
    u64,
    u64,
    std::collections::BTreeSet<drift_core::EntityId>,
    usize,
) {
    let ed = &h.state().drawing.editor;
    let (doc, history) = (&ed.doc, &ed.history);
    (
        doc.revision(),
        history.recorded(),
        ed.selection.clone(),
        doc.len(),
    )
}

fn circle_call() -> serde_json::Value {
    json!({ "tool": "add_geometry", "args": circle() })
}

#[test]
fn a_proposal_changes_nothing_until_it_is_accepted() {
    let Some((mut h, mut c, dir)) = linked("propose") else {
        return;
    };
    let line = user_line(&mut h, 0.0);
    h.state_mut().drawing.editor.selection = [line].into();
    h.run_steps(2);
    context(&mut h, &mut c);
    let was = state(&h);
    let file = dir.join("never.drift");
    let calls = json!([
        circle_call(),
        { "tool": "delete", "args": { "ids": [line.to_string()] } },
        { "tool": "run_script", "args": { "script":
            format!("circle k r 5 at 0,0\nblock B of k\nsave B to \"{}\"", file.display()) } },
    ]);
    let out = call(
        &mut h,
        &mut c,
        "propose",
        json!({ "calls": calls, "note": "Swap the line for a circle", "render": true }),
    );
    assert!(!out.is_error, "{}", out.json);
    assert!(out.image.is_some());
    let would = out.json["would"].to_string();
    assert!(
        would.contains("Adds") && would.contains("Deletes 1 curve"),
        "{would}"
    );
    assert_eq!(state(&h), was);
    assert!(!file.exists());
    h.run_steps(2);
    assert!(h.query_by_label("Swap the line for a circle").is_some());
    save_png("drift_ui_proposal.png", &mut h);
    assert_eq!(
        context(&mut h, &mut c)["proposal_waiting"],
        "Swap the line for a circle"
    );
    // Accepted: one step, with its words, which the assistant is told of once, as its own.
    h.get_by_label("Accept").click();
    h.run_steps(3);
    assert!(h.state().drawing.proposal.is_none());
    assert!(file.exists(), "what it saves is saved now");
    {
        let ed = &h.state().drawing.editor;
        assert_eq!(ed.history.recorded(), was.1 + 1);
        let label = ed.history.undo_label();
        assert_eq!(label, Some("Assistant: Swap the line for a circle"));
        assert!(!ed.doc.contains(line));
    }
    let out = call(&mut h, &mut c, "analyze", json!({}));
    let told = &out.json["proposal_answer"][0];
    assert_eq!(told["answer"], "accepted", "{}", out.json);
    let made = told["results"][0]["result"].to_string();
    assert!(made.contains("\"e"), "its ids: {made}");
    assert!(out.json.get("user_edits").is_none(), "{}", out.json);
    let now = context(&mut h, &mut c);
    assert!(now.get("proposal_answer").is_none());
    assert_eq!(now["changes"]["steps"], json!([]));
    // One undo, and it is as it was.
    assert!(h.state_mut().drawing.editor.undo());
    assert!(h.state().drawing.editor.doc.contains(line));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_proposal_is_rejected_withdrawn_or_refused() {
    let Some((mut h, mut c, dir)) = linked("propose-no") else {
        return;
    };
    let was = state(&h);
    let propose = |calls: serde_json::Value| json!({ "calls": calls, "note": "A disc" });
    assert!(!call(&mut h, &mut c, "propose", propose(json!([circle_call()]))).is_error);
    h.run_steps(2);
    h.get_by_label("Reject").click();
    h.run_steps(3);
    assert!(h.state().drawing.proposal.is_none());
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert_eq!(out.json["proposal_answer"][0]["answer"], "rejected");
    // Withdrawn by its assistant; held against another's.
    assert!(!call(&mut h, &mut c, "propose", propose(json!([circle_call()]))).is_error);
    let mut two = connect(&mut h, &dir);
    let out = call(&mut h, &mut two, "propose", propose(json!([circle_call()])));
    assert!(out.is_error && out.json.to_string().contains("another assistant"));
    let out = call(&mut h, &mut c, "propose", json!({ "calls": [] }));
    assert_eq!(out.json["withdrawn"], true);
    // What doesn't work, does nothing, writes a file or says nothing isn't shown.
    for (calls, words) in [
        (
            json!([{ "tool": "delete", "args": { "ids": ["e999"] } }]),
            "e999",
        ),
        (json!([{ "tool": "analyze" }]), "change nothing"),
        (
            json!([circle_call(), { "tool": "export", "args": { "path": "a.svg" } }]),
            "export",
        ),
        (
            json!([circle_call(), { "tool": "propose", "args": { "calls": [] } }]),
            "of its own",
        ),
    ] {
        let out = call(&mut h, &mut c, "propose", propose(calls));
        assert!(
            out.is_error && out.json.to_string().contains(words),
            "{}",
            out.json
        );
    }
    let out = call(
        &mut h,
        &mut c,
        "propose",
        json!({ "calls": [circle_call()] }),
    );
    assert!(out.is_error && out.json.to_string().contains("note"));
    assert!(h.state().drawing.proposal.is_none());
    assert_eq!(state(&h), was);
    let _ = std::fs::remove_dir_all(&dir);
}

/// After an edit, what is shown is brought up to date before it can be accepted, and says so if
/// it no longer fits. What the user did meanwhile is still told.
#[test]
fn a_proposal_follows_the_drawing_before_it_is_accepted() {
    let Some((mut h, mut c, dir)) = linked("propose-edit") else {
        return;
    };
    let line = user_line(&mut h, 0.0);
    h.state_mut().drawing.editor.selection = [line].into();
    context(&mut h, &mut c);
    let args = json!({ "note": "Level it", "calls": [
        { "tool": "run_script", "args": { "script": "horizontal selection" } }] });
    assert!(!call(&mut h, &mut c, "propose", args).is_error);
    // (The picks are those it was proposed with.)
    h.state_mut().drawing.editor.selection.clear();
    user_line(&mut h, 700.0);
    assert!(h.query_by_label("Accept").is_none());
    let steps = h.state().drawing.editor.history.recorded();
    h.get_by_label("Update preview").click();
    h.run_steps(3);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps);
    h.get_by_label("Accept").click();
    h.run_steps(3);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps + 1);
    let now = context(&mut h, &mut c);
    assert_eq!(now["proposal_answer"][0]["answer"], "accepted");
    assert_eq!(
        now["changes"]["steps"],
        json!([{ "step": "Line", "by": "the user" }])
    );
    // What it is about is gone.
    let args = json!({ "note": "Delete it", "calls": [
        { "tool": "delete", "args": { "ids": [line.to_string()] } }] });
    assert!(!call(&mut h, &mut c, "propose", args).is_error);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection = [line].into();
        ed.delete_selection();
    }
    h.run_steps(2);
    h.get_by_label("Update preview").click();
    h.run_steps(3);
    assert!(h.query_by_label("Accept").is_none());
    assert!(h.query_by_label_contains("doesn't fit").is_some());
    h.get_by_label("Reject").click();
    h.run_steps(2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_the_preference_on_assistants_only_propose() {
    let Some((mut h, mut c, dir)) = linked("propose-only") else {
        return;
    };
    // (As it is kept for the next start.)
    h.state_mut().ai_proposes = true;
    let kept = h.state().view_prefs();
    h.state_mut().ai_proposes = false;
    h.state_mut().apply_view_prefs(&kept);
    assert!(h.state().ai_proposes);
    let was = state(&h);
    for (tool, args) in [
        ("add_geometry", circle()),
        ("batch", json!({ "calls": [circle_call()] })),
        ("run_script", json!({ "script": "point p at 0,0" })),
        ("undo", json!({})),
    ] {
        let out = call(&mut h, &mut c, tool, args);
        assert!(
            out.is_error && out.json.to_string().contains("propose"),
            "{}",
            out.json
        );
    }
    assert_eq!(state(&h), was);
    let check = json!({ "script": "point p at 0,0", "check": true });
    for (tool, args) in [("analyze", json!({})), ("run_script", check)] {
        let out = call(&mut h, &mut c, tool, args);
        assert!(!out.is_error, "{}", out.json);
    }
    let args = json!({ "calls": [circle_call()], "note": "A disc" });
    assert!(!call(&mut h, &mut c, "propose", args).is_error);
    h.run_steps(2);
    h.get_by_label("Accept").click();
    h.run_steps(3);
    assert_eq!(circles(&h), [1]);
    let _ = std::fs::remove_dir_all(&dir);
}

// (What a review of the above found.)

fn tried<'a>(h: &'a Harness<'static, DriftApp>) -> &'a crate::agent::propose::Tried {
    let p = h.state().drawing.proposal.as_ref().expect("a proposal");
    p.tried.as_ref().unwrap_or_else(|e| panic!("{e}"))
}

fn accept(h: &mut Harness<'static, DriftApp>) {
    h.run_steps(2);
    h.get_by_label("Accept").click();
    h.run_steps(3);
}

/// Whatever the window is at by then, the drawing becomes what was shown: here with another
/// layer current, a group open and a tool in hand that draws construction.
#[test]
fn what_is_accepted_is_what_was_shown() {
    let Some((mut h, mut c, dir)) = linked("propose-same") else {
        return;
    };
    let (a, b) = (user_line(&mut h, 0.0), user_line(&mut h, 100.0));
    let (first, other) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection = [a, b].into();
        let group = ed.make_group().unwrap();
        ed.doc.begin();
        let other = ed.doc.add_layer(drift_core::Layer::new("Other"));
        ed.commit("Layer");
        ed.open_group = Some(group);
        (ed.doc.current_layer(), other)
    };
    let args = json!({ "calls": [circle_call()], "note": "A disc" });
    let out = call(&mut h, &mut c, "propose", args);
    assert!(!out.is_error, "{}", out.json);
    let shown = tried(&h).editor.doc.clone();
    {
        let app = h.state_mut();
        app.set_tool(crate::ToolKind::Line);
        app.drawing.editor.prefs.draw_construction = true;
        let doc = &mut app.drawing.editor.doc;
        doc.set_current_layer_unrecorded(other).unwrap();
    }
    accept(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let list = |doc: &drift_core::Document| doc.iter().map(|(id, e)| (id, *e)).collect::<Vec<_>>();
    assert_eq!(list(&ed.doc), list(&shown));
    assert_eq!(ed.doc.current_layer(), other, "the user's own choice stays");
    let disc = *ed.selection.first().unwrap();
    assert_eq!(ed.doc.get(disc).unwrap().layer, first);
    // Ids go on from there, and its step undoes and redoes.
    let next = user_line(&mut h, 400.0);
    assert!(next > disc);
    let ed = &mut h.state_mut().drawing.editor;
    assert!(ed.undo() && ed.undo() && !ed.doc.contains(disc));
    assert!(ed.redo() && ed.doc.contains(disc));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_proposal_waits_for_a_block_edit_to_finish() {
    let Some((mut h, mut c, dir)) = linked("propose-block") else {
        return;
    };
    let line = user_line(&mut h, 0.0);
    let args = json!({ "calls": [circle_call()], "note": "A disc" });
    let script = format!("block B of {line}");
    assert!(!call(&mut h, &mut c, "run_script", json!({ "script": script })).is_error);
    assert!(!call(&mut h, &mut c, "propose", args.clone()).is_error);
    {
        let ed = &mut h.state_mut().drawing.editor;
        let copy = ed.doc.instances().next().unwrap().0;
        ed.edit_block(copy);
        assert!(ed.block_edit.is_some());
    }
    h.run_steps(2);
    let steps = h.state().drawing.editor.history.recorded();
    let ctx = h.ctx.clone();
    h.state_mut().accept_proposal(&ctx, 0.0);
    h.run_steps(2);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps);
    assert!(h.query_by_label_contains("being edited in place").is_some());
    let out = call(&mut h, &mut c, "propose", args);
    assert!(out.is_error && out.json.to_string().contains("in place"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The panel and the ghost say all of it: moves, settings, texts that go, files, and what isn't
/// drawn; and nothing that is hidden.
#[test]
fn a_proposal_says_and_shows_what_it_does() {
    let Some((mut h, mut c, dir)) = linked("propose-says") else {
        return;
    };
    let line = user_line(&mut h, 0.0);
    let text = call(
        &mut h,
        &mut c,
        "add_text",
        json!({ "text": "HELLO", "at": [0, 300], "height": 50 }),
    );
    let text = text.json["id"]
        .as_str()
        .or(text.json["created"].as_str())
        .map(str::to_owned);
    let text = text.unwrap_or_else(|| {
        let doc = &h.state().drawing.editor.doc;
        doc.texts().next().unwrap().0.to_string()
    });
    let mut propose = |h: &mut Harness<'static, DriftApp>, tool: &str, args: serde_json::Value| {
        let args = json!({ "note": "So", "calls": [{ "tool": tool, "args": args }] });
        let out = call(h, &mut c, "propose", args);
        assert!(!out.is_error, "{}", out.json);
        out.json["would"].to_string()
    };
    let ids = json!([line.to_string()]);
    let said = propose(
        &mut h,
        "transform",
        json!({ "op": "move", "ids": ids, "by": [0, 50] }),
    );
    assert_eq!(said, "[\"Changes 1 curve\"]");
    assert_eq!((tried(&h).new.len(), tried(&h).gone.len()), (1, 0));
    assert!(!tried(&h).unseen);
    let said = propose(&mut h, "set_scale", json!({ "scale": 50 }));
    assert!(said.contains("settings") && tried(&h).unseen, "{said}");
    h.run_steps(2);
    assert!(h.query_by_label_contains("Not all of it shows").is_some());
    let said = propose(&mut h, "delete", json!({ "ids": [text] }));
    assert_eq!(said, "[\"Deletes 1 text\"]");
    assert_eq!((tried(&h).new.len(), tried(&h).gone.len()), (0, 4));
    // A file, there already or not.
    let file = dir.join("B.drift");
    let script = format!(
        "circle k r 5 at 0,0\nblock B of k\nsave B to \"{}\"",
        file.display()
    );
    let said = propose(&mut h, "run_script", json!({ "script": script }));
    assert!(
        said.contains("Writes B.drift in ") && !said.contains("in place"),
        "{said}"
    );
    std::fs::write(&file, b"mine").unwrap();
    let said = propose(&mut h, "run_script", json!({ "script": script }));
    assert!(said.contains("in place of the file there"), "{said}");
    assert_eq!(std::fs::read(&file).unwrap(), b"mine");
    // On a hidden layer nothing shows.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let layer = ed.doc.current_layer();
        ed.set_layers_visible(&[(layer, false)], "Hide");
    }
    propose(
        &mut h,
        "transform",
        json!({ "op": "move", "ids": ids, "by": [0, 50] }),
    );
    assert!(tried(&h).unseen);
    assert!(tried(&h).new.is_empty() && tried(&h).gone.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn accepting_leaves_the_users_picks_when_it_makes_nothing() {
    let Some((mut h, mut c, dir)) = linked("propose-picks") else {
        return;
    };
    let (a, b) = (user_line(&mut h, 0.0), user_line(&mut h, 100.0));
    h.state_mut().drawing.editor.selection = [a].into();
    let args =
        json!({ "note": "1:50", "calls": [{ "tool": "set_scale", "args": { "scale": 50 } }] });
    assert!(!call(&mut h, &mut c, "propose", args).is_error);
    h.state_mut().drawing.editor.selection = [b].into();
    accept(&mut h);
    assert_eq!(h.state().drawing.editor.doc.draft_style().scale, 50.0);
    assert_eq!(h.state().drawing.editor.selection, [b].into());
    assert!(context(&mut h, &mut c)["selection"].get("note").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_proposal_for_a_closed_drawing_gets_an_answer() {
    let Some((mut h, mut c, dir)) = linked("propose-closed") else {
        return;
    };
    let args = json!({ "calls": [circle_call()], "note": "A disc" });
    assert!(!call(&mut h, &mut c, "propose", args).is_error);
    // A new drawing isn't put in place of one that something is proposed for.
    user_new(&mut h);
    assert_eq!(h.state().drawing_count(), 2);
    let mine = h.state().tab(0).unwrap().id;
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert!(out.json.get("proposal_answer").is_none(), "{}", out.json);
    h.state_mut().close_drawing(mine);
    h.run_steps(2);
    let out = call(&mut h, &mut c, "analyze", json!({}));
    let answer = out.json["proposal_answer"][0]["answer"].as_str().unwrap();
    assert!(answer.contains("closed"), "{}", out.json);
    let out = call(&mut h, &mut c, "analyze", json!({}));
    assert!(out.json.get("proposal_answer").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Proposed and accepted, a change comes out as made directly, rooms and fills that follow the
/// curves round them too; and so does the next edit.
#[test]
fn an_accepted_proposal_is_as_the_change_made_directly() {
    let corners = [[0, 0], [1000, 0], [1000, 1000], [0, 1000]];
    let set_up = |h: &mut Harness<'static, DriftApp>, kind: &str| -> Vec<String> {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let at = corners.map(|[x, y]| ed.doc.add_point(DVec2::new(x.into(), y.into())));
        let lines: Vec<_> = (0..4)
            .map(|k| ed.doc.add_line(at[k], at[(k + 1) % 4]).unwrap())
            .collect();
        ed.commit("Square");
        match kind {
            "room" => {
                ed.doc.begin();
                ed.doc.add_room(drift_core::Room {
                    name: "Hall".into(),
                    number: String::new(),
                    at: DVec2::new(500.0, 500.0),
                    lines: true,
                });
                ed.commit("Room");
            }
            _ => {}
        }
        h.run_steps(3);
        lines.iter().map(ToString::to_string).collect()
    };
    for (kind, tool) in [
        ("room", "move"),
        ("fill", "move"),
        ("fill", "across"),
        ("room", "delete"),
    ] {
        let saved = [false, true].map(|proposed| {
            let (mut h, mut c, dir) = linked(&format!("same-{kind}-{tool}-{proposed}"))?;
            let ids = set_up(&mut h, kind);
            if kind == "fill" {
                let out = call(&mut h, &mut c, "add_fill", json!({ "at": [500, 500] }));
                assert!(!out.is_error, "{}", out.json);
            }
            let one = match tool {
                "move" => json!({ "tool": "transform",
                    "args": { "op": "move", "ids": ids, "by": [5000, 0] } }),
                "across" => json!({ "tool": "add_geometry", "args": { "items": [
                    { "type": "line", "from": [500, -100], "to": [500, 1100] }] } }),
                _ => json!({ "tool": "delete", "args": { "ids": [ids[0]] } }),
            };
            let args = json!({ "calls": [one], "note": "So" });
            let how = if proposed { "propose" } else { "batch" };
            let args = if proposed {
                args
            } else {
                json!({ "calls": args["calls"] })
            };
            let out = call(&mut h, &mut c, how, args);
            assert!(!out.is_error, "{}", out.json);
            if proposed {
                accept(&mut h);
            }
            h.run_steps(3);
            let text = |h: &Harness<'static, DriftApp>| {
                drift_io::save(&h.state().drawing.editor.doc, &Default::default())
            };
            let first = text(&h);
            user_line(&mut h, 20_000.0);
            h.run_steps(3);
            let next = text(&h);
            let ed = &mut h.state_mut().drawing.editor;
            assert!(ed.undo() && ed.undo());
            let back = text(&h);
            let _ = std::fs::remove_dir_all(&dir);
            Some([first, next, back])
        });
        let [Some(direct), Some(proposed)] = saved else {
            return;
        };
        for (k, when) in ["after it", "after the next edit", "undone"]
            .iter()
            .enumerate()
        {
            assert!(
                direct[k] == proposed[k],
                "{kind}, {tool}: not the same {when}"
            );
        }
    }
}

/// What is written over is asked about; an open drawing's own file never is; and a write that
/// fails says what was done.
#[test]
fn accepting_writes_only_what_it_may() {
    let Some((mut h, mut c, dir)) = linked("propose-files") else {
        return;
    };
    let propose = |h: &mut Harness<'static, DriftApp>,
                   c: &mut LinkClient,
                   files: &[&std::path::Path]| {
        let mut script = String::from("circle k r 5 at 0,0\nblock B of k\n");
        for f in files {
            script.push_str(&format!("save B to \"{}\"\n", f.display()));
        }
        let args = json!({ "note": "So", "calls": [{ "tool": "run_script", "args": { "script": script } }] });
        let out = call(h, c, "propose", args);
        assert!(!out.is_error, "{}", out.json);
    };
    let steps = h.state().drawing.editor.history.recorded();
    let plan = dir.join("plan.drift");
    propose(&mut h, &mut c, &[&plan]);
    std::fs::write(&plan, b"the drawing").unwrap();
    h.state_mut().drawing.file.path = Some(plan.clone());
    accept(&mut h);
    assert!(
        h.query_by_label_contains("a drawing that is open")
            .is_some()
    );
    assert_eq!(std::fs::read(&plan).unwrap(), b"the drawing");
    h.state_mut().drawing.file.path = None;
    let (a, sub) = (dir.join("a.drift"), dir.join("sub"));
    std::fs::create_dir(&sub).unwrap();
    propose(&mut h, &mut c, &[&a, &sub.join("b.drift")]);
    std::fs::remove_dir(&sub).unwrap();
    accept(&mut h);
    assert!(
        h.query_by_label_contains("The drawing wasn't changed")
            .is_some()
    );
    assert!(h.query_by_label_contains("written before that").is_some() && a.exists());
    assert_eq!(h.state().drawing.editor.history.recorded(), steps);
    let _ = std::fs::remove_dir_all(&dir);
}
