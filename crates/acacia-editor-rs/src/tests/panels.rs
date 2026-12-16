use crate::{
    EditorContext, EditorGui, EditorOverlay, EditorOverlayDeclaration, EditorOverlayRegistry, SettingsPage, Value,
};
use crate::{EditorPluginSession, json};
use std::{cell::RefCell, rc::Rc};

#[test]
fn a_new_editor_session_has_no_live_panels() {
    let session = EditorPluginSession::new(|_, _| Ok(json!(null)));
    assert_eq!(session.call("overlaySnapshot", &json!(null)).unwrap(), json!([]));
    assert_eq!(session.call("settingsSnapshot", &json!(null)).unwrap(), json!(null));
}

fn log(message: Value) -> Result<Value, crate::EditorContextError> {
    EditorContext::current()?.invoke("panel.test", message)
}

#[derive(Default)]
struct RetainedPage {
    showing: usize,
}
#[crate::settings_page("Tests/Retained")]
impl SettingsPage for RetainedPage {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.showing += 1;
        log(json!(["gui", self.showing]))?;
        gui.load("editor/Retained.html")?;
        gui.request_repaint()?;
        gui.on_action("apply", |page, gui, _| {
            page.set_value("grid/size", "32")?;
            gui.request_repaint()?;
            Ok(())
        })?;
        KEPT.with(|kept| *kept.borrow_mut() = Some(gui.clone()));
        if log(json!("failGui"))? == true {
            return Err("page GUI failed".into());
        }
        Ok(())
    }
    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!("deactivate"))?;
        Ok(())
    }
}
thread_local! { static KEPT: RefCell<Option<EditorGui<RetainedPage>>> = const { RefCell::new(None) }; }

#[acacia_script_rs::script::editor::menu_item("Tests/Retired Page GUI")]
fn retired_page_gui() {
    KEPT.with(|kept| assert!(kept.borrow().as_ref().unwrap().request_repaint().is_err()));
}

fn session(fail_gui: bool) -> (EditorPluginSession, Rc<RefCell<Vec<Value>>>) {
    let log = Rc::new(RefCell::new(vec![]));
    let heard = log.clone();
    let session = EditorPluginSession::new(move |api, message| {
        assert_eq!(api, "panel.test");
        if message == "failGui" {
            return Ok(json!(fail_gui));
        }
        heard.borrow_mut().push(message);
        Ok(Value::Null)
    });
    (session, log)
}

#[test]
fn settings_pages_reuse_values_with_a_fresh_gui_and_ignore_old_showings() {
    let (session, log) = session(false);
    session.call("settingsShow", &json!("Tests/Retained")).unwrap();
    let first = session.call("settingsSnapshot", &Value::Null).unwrap();
    session.call("settingsShow", &json!("Tests/Retained")).unwrap();
    assert_eq!(*log.borrow(), [json!(["gui", 1])]);
    session.call("settingsShow", &Value::Null).unwrap();
    session.call("command", &json!("menu:Tests/Retired Page GUI")).unwrap();
    session.call("settingsShow", &json!("Tests/Retained")).unwrap();
    let second = session.call("settingsSnapshot", &Value::Null).unwrap();
    assert_ne!(first["instance"], second["instance"]);
    assert_eq!(second["repaints"], 1);
    session
        .call("settingsPresent", &json!({"instance": first["instance"], "canvas": 12}))
        .unwrap();
    assert_eq!(session.call("panelFailures", &Value::Null).unwrap(), json!([]));
    assert_eq!(session.call("guiOwns", &json!({"owner": {"kind": "settingsPage", "path": "Tests/Retained"}, "instance": second["instance"], "canvas": 12})).unwrap(), false);
    assert_eq!(
        *log.borrow(),
        [json!(["gui", 1]), json!("deactivate"), json!(["gui", 2])]
    );
    assert!(session.shutdown().is_empty());
    assert_eq!(log.borrow().last(), Some(&json!("deactivate")));
    KEPT.with(|kept| kept.borrow_mut().take());
}

#[test]
fn failed_settings_gui_deactivates_and_drops_actions_before_retrying() {
    let (session, log) = session(true);
    assert!(matches!(
        session.call("settingsShow", &json!("Tests/Retained")),
        Err(crate::EditorSessionError::PanelFailures(failures)) if failures.to_string().contains("page GUI failed")
    ));
    assert!(session.call("settingsSnapshot", &Value::Null).unwrap().is_null());
    session.call("command", &json!("menu:Tests/Retired Page GUI")).unwrap();
    assert!(session.call("settingsShow", &json!("Tests/Retained")).is_err());
    assert_eq!(
        *log.borrow(),
        [
            json!(["gui", 1]),
            json!("deactivate"),
            json!(["gui", 2]),
            json!("deactivate")
        ]
    );
    assert!(session.shutdown().is_empty());
    KEPT.with(|kept| kept.borrow_mut().take());
}

struct OrderedOverlay(&'static str);
impl EditorOverlay for OrderedOverlay {
    fn on_created(&mut self, viewport: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!(["created", self.0, viewport]))?;
        Ok(())
    }
    fn create_panel_content(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!(["gui", self.0]))?;
        gui.load("editor/Overlay.html")?;
        if self.0 == "b" {
            return Err("broken overlay GUI".into());
        }
        Ok(())
    }
    fn on_will_be_destroyed(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!(["destroyed", self.0]))?;
        Ok(())
    }
}
#[acacia_script_rs::script::editor::menu_item("Tests/Register Panels")]
fn register_panels() {
    for id in ["c", "b", "a"] {
        EditorOverlayRegistry::register(
            EditorOverlayDeclaration {
                id: id.into(),
                title: id.into(),
                default_display: true,
            },
            move || OrderedOverlay(id),
        )
        .unwrap();
    }
}
#[test]
fn overlay_panels_construct_in_order_keep_successes_and_destroy_in_reverse() {
    let (session, log) = session(false);
    session.call("command", &json!("menu:Tests/Register Panels")).unwrap();
    assert!(matches!(
        session.call("overlayOpen", &json!("viewport")),
        Err(crate::EditorSessionError::PanelFailures(failures)) if failures.to_string().contains("broken overlay GUI")
    ));
    assert_eq!(
        session
            .call("overlaySnapshot", &Value::Null)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    session.call("overlayOpen", &json!("viewport")).unwrap();
    session.call("overlayClose", &json!("viewport")).unwrap();
    assert_eq!(
        *log.borrow(),
        [
            json!(["created", "a", "viewport"]),
            json!(["gui", "a"]),
            json!(["created", "b", "viewport"]),
            json!(["gui", "b"]),
            json!(["destroyed", "b"]),
            json!(["created", "c", "viewport"]),
            json!(["gui", "c"]),
            json!(["destroyed", "c"]),
            json!(["destroyed", "a"])
        ]
    );
}

#[derive(Default)]
struct DuplicateFirst;
#[crate::settings_page("Tests/Duplicate", keywords = ["first"])]
impl SettingsPage for DuplicateFirst {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!("first"))?;
        Ok(())
    }
}
#[derive(Default)]
struct DuplicateSecond;
#[crate::settings_page("Tests/Duplicate", keywords = ["second"])]
impl SettingsPage for DuplicateSecond {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(json!("second"))?;
        Ok(())
    }
}

#[test]
fn duplicate_settings_paths_use_the_first_declaration_and_its_exact_factory() {
    use acacia_script_host::{
        editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::document::ordered_declarations,
    };
    let expected = ordered_declarations(&EDITOR_DECLARATIONS)
        .iter()
        .find_map(|entry| match &entry.kind {
            EditorDeclarationKind::SettingsPage(page) if page.path == "Tests/Duplicate" => Some(page.keywords[0]),
            _ => None,
        })
        .unwrap();
    let (session, log) = session(false);
    session.call("settingsShow", &json!("Tests/Duplicate")).unwrap();
    assert_eq!(*log.borrow(), [json!(expected)]);
    assert!(session.call("settingsShow", &json!("missing")).is_err());
    assert_eq!(
        session.call("settingsSnapshot", &Value::Null).unwrap()["path"],
        "Tests/Duplicate"
    );
}

#[test]
fn shutdown_destroys_viewport_panels_before_deactivating_the_settings_page() {
    let (session, log) = session(false);
    session.call("command", &json!("menu:Tests/Register Panels")).unwrap();
    assert!(session.call("overlayOpen", &json!("viewport")).is_err());
    session.call("settingsShow", &json!("Tests/Retained")).unwrap();
    log.borrow_mut().clear();
    assert!(session.shutdown().is_empty());
    assert_eq!(
        *log.borrow(),
        [
            json!(["destroyed", "c"]),
            json!(["destroyed", "a"]),
            json!("deactivate")
        ]
    );
    KEPT.with(|kept| kept.borrow_mut().take());
}

#[acacia_script_rs::script::editor::menu_item("Tests/Verify Overlay Registry")]
fn verify_overlay_registry() {
    let list = EditorOverlayRegistry::get_registered_overlays().unwrap();
    log(json!([
        "overlays",
        list.iter().map(|d| d.id.clone()).collect::<Vec<_>>()
    ]))
    .unwrap();
}

#[test]
fn overlay_registry_and_session_drop_run_registered_cleanups() {
    let (session, log) = session(false);
    session.call("command", &json!("menu:Tests/Register Panels")).unwrap();
    session
        .call("command", &json!("menu:Tests/Verify Overlay Registry"))
        .unwrap();
    assert_eq!(*log.borrow(), [json!(["overlays", ["a", "b", "c"]])]);

    session.call("settingsShow", &json!("Tests/Retained")).unwrap();
    log.borrow_mut().clear();
    drop(session);
    assert!(log.borrow().contains(&json!("deactivate")));
    KEPT.with(|kept| kept.borrow_mut().take());
}

#[test]
fn overlay_registered_returns_sorted_overlay_declarations() {
    let (session, _) = session(false);
    assert_eq!(session.call("overlayRegistered", &Value::Null).unwrap(), json!([]));
    session.call("command", &json!("menu:Tests/Register Panels")).unwrap();
    let registered: Vec<EditorOverlayDeclaration> =
        serde_json::from_value(session.call("overlayRegistered", &Value::Null).unwrap()).unwrap();
    let ids: Vec<&str> = registered.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"]);
}
