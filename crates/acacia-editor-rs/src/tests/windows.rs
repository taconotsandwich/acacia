use crate::{
    EditorContext, EditorGui, EditorPluginSession, EditorWindow, EditorWindows, Value, WindowHandle, editor_window,
    json,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

#[test]
fn window_snapshot_is_owned_by_the_loaded_rust_session() {
    let session = EditorPluginSession::new(|_, _| Err("unexpected host request".into()));
    let snapshot = session.call("windowSnapshot", &json!(null)).unwrap();
    assert_eq!(snapshot["open"], json!({}));
    assert_eq!(snapshot["closePrompts"], json!([]));
    assert_eq!(snapshot["failures"], json!([]));
    session.shutdown();
    assert!(session.call("windowSnapshot", &json!(null)).is_err());
}

fn heard(name: &str, value: i32) -> Result<bool, crate::EditorContextError> {
    Ok(EditorContext::current()?
        .invoke("fixture.window", json!({"name": name, "value": value}))?
        .as_bool()
        .unwrap_or(false))
}

#[derive(Default)]
struct Palette {
    value: i32,
}
#[editor_window(id = "test.palette", title = "Palette", instances = "Multiple", fields = [value])]
impl EditorWindow for Palette {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("enable", self.value)?;
        window
            .properties_mut()?
            .set_update_interval(Duration::from_millis(25))?;
        Ok(())
    }
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert!(gui.document().unwrap().is_none());
        for refused in [
            "../outside.html",
            "package://",
            "package://acacia-audio",
            "package://Acacia/panel.html",
            "package://acacia-audio/../panel.html",
            "package:///panel.html",
        ] {
            assert!(gui.load(refused).is_err(), "{refused}");
        }
        gui.load("package://acacia-audio/editor/mixer.html")?;
        gui.load("assets/editor/Palette.html")?;
        gui.on_action("apply", |window, gui, _| {
            window.value += 1;
            gui.window()?.properties_mut()?.has_unsaved_changes = true;
            gui.request_repaint()?;
            Ok(())
        })?;
        heard("gui", self.value)?;
        Ok(())
    }
    fn on_update(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.value += 1;
        heard("update", self.value)?;
        Ok(())
    }
    fn on_focus(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("focus", 0)?;
        Ok(())
    }
    fn on_lost_focus(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("lost", 0)?;
        Ok(())
    }
    fn on_selection_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("selection", 0)?;
        Ok(())
    }
    fn on_hierarchy_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("hierarchy", 0)?;
        Ok(())
    }
    fn on_project_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("project", 0)?;
        Ok(())
    }
    fn on_became_visible(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("visible", 0)?;
        Ok(())
    }
    fn on_became_invisible(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("invisible", 0)?;
        Ok(())
    }
    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if heard("save", self.value)? {
            return Err("fixture save failed".into());
        }
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }
    fn discard_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("discard", self.value)?;
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }
    fn on_disable(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("disable", self.value)?;
        self.value += 1000;
        Ok(())
    }
    fn on_closed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("closed", 0)?;
        Ok(())
    }
}

#[derive(Default)]
struct Quiet;
#[editor_window(id = "test.quiet", fields = [])]
impl EditorWindow for Quiet {
    #[cfg(any())]
    fn on_update(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        panic!("a disabled override must not schedule the default callback")
    }
}

#[derive(Default)]
struct EarlyClose;
#[editor_window(id = "test.close")]
impl EditorWindow for EarlyClose {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window.close()?;
        Ok(())
    }
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        panic!("a self-closed window must not create its GUI")
    }
}

#[derive(Default)]
struct Broken;
#[editor_window(id = "test.broken")]
impl EditorWindow for Broken {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("fixture GUI failed".into())
    }
    fn on_disable(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard("broken.disabled", 0)?;
        Ok(())
    }
}

#[crate::menu_item("Tests/Palette Twins")]
fn palette_twins() {
    let first = EditorWindows::open::<Palette>().unwrap();
    assert_eq!(EditorWindows::open::<Palette>().unwrap().instance(), first.instance());
    assert_eq!(
        EditorWindows::try_find::<Palette>().unwrap().unwrap().instance(),
        first.instance()
    );
    let second = EditorWindows::open_new::<Palette>().unwrap();
    assert_ne!(second.instance(), first.instance());
    first.properties_mut().unwrap().has_unsaved_changes = true;
}

type Calls = Rc<RefCell<Vec<(String, i32)>>>;
fn session(calls: &Calls, fail: &Rc<Cell<bool>>) -> EditorPluginSession {
    let calls = calls.clone();
    let fail = fail.clone();
    EditorPluginSession::new(move |api, args| {
        assert_eq!(api, "fixture.window");
        calls.borrow_mut().push((
            args["name"].as_str().unwrap().into(),
            args["value"].as_i64().unwrap() as i32,
        ));
        Ok(json!(fail.get()))
    })
}
fn snapshot(session: &EditorPluginSession) -> Value {
    session.call("windowSnapshot", &Value::Null).unwrap()
}
fn names(calls: &Calls) -> Vec<String> {
    std::mem::take(&mut *calls.borrow_mut())
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn window_lifecycle_uses_visibility_focus_events_and_generated_update_capability() {
    let calls = Calls::default();
    let session = session(&calls, &Rc::new(Cell::new(false)));
    session.call("windowOpen", &json!("test.palette")).unwrap();
    assert_eq!(names(&calls), ["enable", "gui"]);
    assert_eq!(
        snapshot(&session)["open"]["test.palette"]["document"],
        "assets/editor/Palette.html"
    );
    session.call("windowVisibility", &json!(["test.palette"])).unwrap();
    session.call("windowVisibility", &json!(["test.palette"])).unwrap();
    session
        .call("windowFocus", &json!({"previous": null, "current": "test.palette"}))
        .unwrap();
    session
        .call("windowFocus", &json!({"previous": "other", "current": null}))
        .unwrap();
    assert_eq!(names(&calls), ["visible", "focus"]);
    for kind in ["hierarchyChanged", "selectionChanged", "assetsChanged"] {
        session.call("event", &json!({"kind": kind})).unwrap();
    }
    assert_eq!(names(&calls), ["hierarchy", "selection", "project"]);
    assert_eq!(session.call("windowUpdate", &json!(0)).unwrap(), false);
    assert_eq!(session.call("windowUpdate", &json!(24)).unwrap(), false);
    assert_eq!(session.call("windowUpdate", &json!(25)).unwrap(), true);
    assert_eq!(session.call("windowUpdate", &json!(26)).unwrap(), false);
    assert_eq!(names(&calls), ["update"]);
    session.call("windowVisibility", &json!([])).unwrap();
    assert_eq!(names(&calls), ["lost", "invisible"]);
    session.call("windowOpen", &json!("test.quiet")).unwrap();
    session.call("windowVisibility", &json!(["test.quiet"])).unwrap();
    assert_eq!(session.call("windowUpdate", &json!(1000)).unwrap(), false);
    assert_eq!(session.call("windowUpdate", &json!(2000)).unwrap(), false);
    assert!(session.call("windowUpdate", &json!(-1)).is_err());
    assert!(names(&calls).is_empty());
    session.call("windowVisibility", &json!(["test.palette"])).unwrap();
    assert_eq!(session.call("windowUpdate", &json!(2100)).unwrap(), false);
    assert_eq!(session.call("windowUpdate", &json!(2125)).unwrap(), true);
}

#[test]
fn unsaved_close_has_instance_request_tokens_and_failed_save_preserves_the_window() {
    let calls = Calls::default();
    let fail = Rc::new(Cell::new(true));
    let session = session(&calls, &fail);
    session.call("command", &json!("menu:Tests/Palette Twins")).unwrap();
    assert_eq!(snapshot(&session)["open"].as_object().unwrap().len(), 2);
    session.call("windowClose", &json!("test.palette")).unwrap();
    let prompt = snapshot(&session)["closePrompts"][0].clone();
    let mut stale = prompt.clone();
    stale["request"] = json!(0);
    stale["decision"] = json!("discard");
    session.call("windowCompleteClose", &stale).unwrap();
    assert_eq!(snapshot(&session)["closePrompts"].as_array().unwrap().len(), 1);
    let mut answer = prompt.clone();
    answer["decision"] = json!("save");
    assert!(matches!(
        session.call("windowCompleteClose", &answer),
        Err(crate::EditorSessionError::Callback(error)) if error.to_string() == "fixture save failed"
    ));
    assert_eq!(snapshot(&session)["closePrompts"], json!([]));
    assert!(snapshot(&session)["open"].get("test.palette").is_some());
    session.call("windowClose", &json!("test.palette")).unwrap();
    let mut answer = snapshot(&session)["closePrompts"][0].clone();
    answer["decision"] = json!("cancel");
    session.call("windowCompleteClose", &answer).unwrap();
    assert!(snapshot(&session)["open"].get("test.palette").is_some());
    session.call("windowClose", &json!("test.palette")).unwrap();
    let mut answer = snapshot(&session)["closePrompts"][0].clone();
    answer["decision"] = json!("discard");
    session.call("windowCompleteClose", &answer).unwrap();
    assert!(snapshot(&session)["open"].get("test.palette").is_none());
    assert!(names(&calls).ends_with(&["discard".into(), "disable".into(), "closed".into()]));
    session.call("windowOpen", &json!("test.palette")).unwrap();
    session.call("windowCompleteClose", &answer).unwrap();
    assert!(snapshot(&session)["open"].get("test.palette").is_some());
}

#[test]
fn reload_captures_before_disable_and_restores_before_enable_without_user_close() {
    let calls = Calls::default();
    let fail = Rc::new(Cell::new(false));
    let old = session(&calls, &fail);
    old.call("windowOpen", &json!("test.palette")).unwrap();
    old.call("windowVisibility", &json!(["test.palette"])).unwrap();
    old.call("windowUpdate", &json!(0)).unwrap();
    old.call("windowUpdate", &json!(25)).unwrap();
    let instance = snapshot(&old)["open"]["test.palette"]["instance"].clone();
    let captured = old.call("windowCapture", &Value::Null).unwrap();
    let fields: Vec<u8> = serde_json::from_value(captured["windows"][0]["fields"].clone()).unwrap();
    assert_eq!(
        acacia_binary::binary_value::decode_table(&fields).unwrap().get("value"),
        Some(&acacia_binary::Value::Integer(1))
    );
    names(&calls);
    old.shutdown();
    assert_eq!(names(&calls), ["disable"]);
    let next = session(&calls, &fail);
    next.call("windowRestore", &captured).unwrap();
    assert!(names(&calls).is_empty());
    assert_eq!(snapshot(&next)["open"], json!({}));
    next.call("windowResume", &Value::Null).unwrap();
    assert_eq!(*calls.borrow(), [("enable".into(), 1), ("gui".into(), 1)]);
    assert_ne!(snapshot(&next)["open"]["test.palette"]["instance"], instance);
    assert!(old.call("windowOpen", &json!("test.palette")).is_err());
}

#[test]
fn closing_on_enable_skips_gui_and_failed_gui_disables_the_instance() {
    let calls = Calls::default();
    let session = session(&calls, &Rc::new(Cell::new(false)));
    session.call("windowOpen", &json!("test.close")).unwrap();
    assert!(snapshot(&session)["open"].as_object().unwrap().is_empty());
    assert!(matches!(
        session.call("windowOpen", &json!("test.broken")),
        Err(crate::EditorSessionError::WindowOpen { id, source })
            if id == "test.broken"
                && matches!(
                    source.as_ref(),
                    crate::EditorSessionError::Callback(error)
                        if error.to_string() == "fixture GUI failed"
                )
    ));
    assert_eq!(names(&calls), ["broken.disabled"]);
    assert!(snapshot(&session)["open"].as_object().unwrap().is_empty());
}

#[test]
fn startup_defers_enable_restores_in_place_and_respects_an_explicit_close() {
    let calls = Calls::default();
    let fail = Rc::new(Cell::new(false));
    let old = session(&calls, &fail);
    old.call("windowOpen", &json!("test.palette")).unwrap();
    old.call("windowVisibility", &json!(["test.palette"])).unwrap();
    old.call("windowUpdate", &json!(0)).unwrap();
    old.call("windowUpdate", &json!(25)).unwrap();
    let state = old.call("windowCapture", &Value::Null).unwrap();
    old.shutdown();
    names(&calls);
    let next = session(&calls, &fail);
    next.call("windowStage", &state).unwrap();
    next.call("windowOpen", &json!("test.palette")).unwrap();
    assert!(names(&calls).is_empty());
    next.call("windowRestore", &Value::Null).unwrap();
    assert!(names(&calls).is_empty());
    next.call("windowResume", &Value::Null).unwrap();
    assert_eq!(*calls.borrow(), [("enable".into(), 1), ("gui".into(), 1)]);
    next.shutdown();
    names(&calls);
    let closed = session(&calls, &fail);
    closed.call("windowStage", &state).unwrap();
    closed.call("windowOpen", &json!("test.palette")).unwrap();
    closed.call("windowClose", &json!("test.palette")).unwrap();
    assert_eq!(names(&calls), ["closed"]);
    closed.call("windowRestore", &Value::Null).unwrap();
    closed.call("windowResume", &Value::Null).unwrap();
    assert!(snapshot(&closed)["open"].as_object().unwrap().is_empty());
    assert!(names(&calls).is_empty());
}

thread_local! {
    static REPAINT_HANDLE: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
}

#[crate::menu_item("Tests/Repaint Palette")]
fn repaint_palette() {
    let handle = EditorWindows::try_find::<Palette>().unwrap().unwrap();
    handle.repaint().unwrap();
    REPAINT_HANDLE.with(|kept| *kept.borrow_mut() = Some(handle));
}

#[crate::menu_item("Tests/Verify Retired Repaint")]
fn verify_retired_repaint() {
    REPAINT_HANDLE.with(|kept| assert!(kept.borrow().as_ref().unwrap().repaint().is_err()));
}

#[test]
fn window_repaint_increments_snapshot_count_and_rejects_retired_handles() {
    let calls = Calls::default();
    let session = session(&calls, &Rc::new(Cell::new(false)));
    session.call("windowOpen", &json!("test.palette")).unwrap();
    assert_eq!(snapshot(&session)["open"]["test.palette"]["repaints"], 0);
    session.call("command", &json!("menu:Tests/Repaint Palette")).unwrap();
    assert_eq!(snapshot(&session)["open"]["test.palette"]["repaints"], 1);
    session.call("windowRetire", &json!("test.palette")).unwrap();
    session
        .call("command", &json!("menu:Tests/Verify Retired Repaint"))
        .unwrap();
    REPAINT_HANDLE.with(|kept| kept.borrow_mut().take());
}

#[derive(Default)]
struct BrokenRestore;

#[editor_window(id = "test.broken_restore")]
impl EditorWindow for BrokenRestore {
    fn restore_fields(&mut self, _: &[u8]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("non-recoverable restore failure".into())
    }
}

#[test]
fn schema_mismatch_warns_and_reopens_window_with_defaults_while_other_errors_still_fail() {
    let calls = Calls::default();
    let fail = Rc::new(Cell::new(false));
    let old = session(&calls, &fail);
    old.call("windowOpen", &json!("test.palette")).unwrap();
    old.call("windowVisibility", &json!(["test.palette"])).unwrap();
    old.call("windowUpdate", &json!(0)).unwrap();
    old.call("windowUpdate", &json!(25)).unwrap();
    let captured = old.call("windowCapture", &Value::Null).unwrap();
    old.shutdown();

    let encode = |entries: &[(&str, acacia_binary::Value)]| {
        let table: acacia_binary::Table = entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        acacia_binary::binary_value::encode_table(&table).unwrap()
    };

    for (fields, expected_path) in [
        (
            encode(&[
                ("value", acacia_binary::Value::Integer(9)),
                ("obsolete", acacia_binary::Value::Integer(1)),
            ]),
            "obsolete",
        ),
        (
            encode(&[("value", acacia_binary::Value::String("wrong".into()))]),
            "value",
        ),
    ] {
        names(&calls);
        let mut bad = captured.clone();
        bad["windows"][0]["fields"] = json!(fields);
        bad["windows"][0]["title"] = json!("Stale Custom Title");

        let next = session(&calls, &fail);
        let restore_warnings = next.call("windowRestore", &bad).unwrap();
        let warnings = restore_warnings.as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings[0].as_str().unwrap();
        assert!(warning.contains("test.palette"), "{warning}");
        assert!(warning.contains(expected_path), "{warning}");

        let resume_warnings = next.call("windowResume", &Value::Null).unwrap();
        assert_eq!(resume_warnings, json!([]));
        assert_eq!(*calls.borrow(), [("enable".into(), 0), ("gui".into(), 0)]);
        let snap = snapshot(&next);
        let open = snap["open"].get("test.palette").expect("window must reopen");
        assert_eq!(open["title"], "");
        next.shutdown();
    }

    let mut non_recoverable = captured.clone();
    non_recoverable["windows"][0]["id"] = json!("test.broken_restore");
    non_recoverable["windows"][0]["declarationId"] = json!("test.broken_restore");
    let next = session(&calls, &fail);
    let restore_warnings = next.call("windowRestore", &non_recoverable).unwrap();
    let warnings = restore_warnings.as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .contains("non-recoverable restore failure"),
        "{warnings:?}"
    );
    next.call("windowResume", &Value::Null).unwrap();
    assert!(snapshot(&next)["open"].get("test.broken_restore").is_none());
    next.shutdown();

    let mut duplicate = captured.clone();
    let first = duplicate["windows"][0].clone();
    duplicate["windows"].as_array_mut().unwrap().push(first);
    let next = session(&calls, &fail);
    let restore_warnings = next.call("windowRestore", &duplicate).unwrap();
    let warnings = restore_warnings.as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].as_str().unwrap().contains("Duplicate restored window id"),
        "{warnings:?}"
    );
    next.call("windowResume", &Value::Null).unwrap();
    assert_eq!(snapshot(&next)["open"].as_object().unwrap().len(), 1);
    next.shutdown();
}
