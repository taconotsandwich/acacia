use crate::window::{EditorWindowDeclaration, EditorWindowInstances};
use crate::{
    EditorContext, EditorGui, EditorPluginSession, EditorWindow, EditorWindowRegistry, EditorWindows, Value,
    WindowHandle, editor_window, json,
};
use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

struct Runtime<T> {
    value: i32,
    marker: PhantomData<T>,
}

struct Reserved;
impl EditorWindow for Reserved {}

#[acacia_script_rs::script::editor::menu_item("Tests/Reserved Window Id")]
fn reserved_window_id() {
    EditorWindowRegistry::register(
        EditorWindowDeclaration {
            id: "retained:2".into(),
            title: "Reserved".into(),
            category: "Tests".into(),
            default_dock_area: "Right".into(),
            instances: EditorWindowInstances::Single,
            opens: vec![],
        },
        || Reserved,
    )
    .unwrap();
    EditorWindows::open::<Retained>().unwrap();
    EditorWindows::open_new::<Retained>().unwrap();
}

#[test]
fn new_instances_do_not_claim_another_declarations_id() {
    use crate::native::HostRequest;
    let token = Cell::new(0u64);
    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => {
            token.set(token.get() + 1);
            Ok(json!(token.get()))
        }
        _ => panic!("unexpected host call"),
    });
    session
        .call("command", &json!("menu:Tests/Reserved Window Id"))
        .unwrap();
    let snapshot = session.call("windowSnapshot", &Value::Null).unwrap();
    assert_eq!(
        snapshot["open"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        ["retained", "retained:3"]
    );
    session.shutdown();
    KEPT.with(|kept| kept.borrow_mut().take());
}
#[editor_window(fields = [value])]
impl<T: 'static> EditorWindow for Runtime<T> {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window
            .properties_mut()?
            .set_update_interval(Duration::from_millis(10))?;
        EditorContext::current()?.invoke("runtime.enabled", json!(self.value))?;
        Ok(())
    }
    fn on_update(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.value += 1;
        Ok(())
    }
}

#[acacia_script_rs::script::editor::menu_item("Tests/Runtime Window")]
fn runtime_window() {
    register_runtime(EditorWindowInstances::Single);
    let first = EditorWindows::open::<Runtime<u8>>().unwrap();
    assert_eq!(
        EditorWindows::try_find::<Runtime<u8>>().unwrap().unwrap().instance(),
        first.instance()
    );
    assert!(EditorWindows::open_new::<Runtime<u8>>().is_err());
}

fn register_runtime(instances: EditorWindowInstances) {
    let seed = 7;
    EditorWindowRegistry::register(
        EditorWindowDeclaration {
            id: "runtime.generic".into(),
            title: "Runtime".into(),
            category: "Tests".into(),
            default_dock_area: "Right".into(),
            instances,
            opens: vec![],
        },
        move || Runtime::<u8> {
            value: seed,
            marker: PhantomData,
        },
    )
    .unwrap();
}

#[acacia_script_rs::script::editor::menu_item("Tests/Runtime Multiple")]
fn runtime_multiple() {
    register_runtime(EditorWindowInstances::Multiple);
    let first = EditorWindows::open::<Runtime<u8>>().unwrap();
    EditorWindows::open_new::<Runtime<u8>>().unwrap();
    first.close().unwrap();
}

#[test]
fn reload_normalizes_a_remaining_multiple_instance_when_the_policy_becomes_single() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let make = || {
        let heard = heard.clone();
        EditorPluginSession::new(move |_, value| {
            heard.borrow_mut().push(value);
            Ok(Value::Null)
        })
    };
    let old = make();
    old.call("command", &json!("menu:Tests/Runtime Multiple")).unwrap();
    let id = old.call("windowSnapshot", &Value::Null).unwrap()["open"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    assert!(id.starts_with("runtime.generic:"));
    old.call("windowVisibility", &json!([id])).unwrap();
    old.call("windowUpdate", &json!(0)).unwrap();
    old.call("windowUpdate", &json!(10)).unwrap();
    let saved = old.call("windowCapture", &Value::Null).unwrap();
    old.shutdown();
    let next = make();
    next.call("windowStage", &saved).unwrap();
    next.call("command", &json!("menu:Tests/Runtime Window")).unwrap();
    next.call("windowResume", &Value::Null).unwrap();
    assert_eq!(heard.borrow().last(), Some(&json!(8)));
    let snapshot = next.call("windowSnapshot", &Value::Null).unwrap();
    assert_eq!(snapshot["open"].as_object().unwrap().len(), 1);
    assert!(snapshot["open"].get("runtime.generic").is_some());
    assert_eq!(snapshot["failures"], json!([]));
}

#[test]
fn typed_runtime_factories_restore_generic_windows_and_generate_update_capability() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let make = || {
        let heard = heard.clone();
        EditorPluginSession::new(move |api, value| {
            assert_eq!(api, "runtime.enabled");
            heard.borrow_mut().push(value);
            Ok(Value::Null)
        })
    };
    let old = make();
    old.call("command", &json!("menu:Tests/Runtime Window")).unwrap();
    old.call("windowVisibility", &json!(["runtime.generic"])).unwrap();
    old.call("windowUpdate", &json!(0)).unwrap();
    assert_eq!(old.call("windowUpdate", &json!(10)).unwrap(), true);
    let state = old.call("windowCapture", &Value::Null).unwrap();
    old.shutdown();
    let next = make();
    next.call("windowRestore", &state).unwrap();
    next.call("command", &json!("menu:Tests/Runtime Window")).unwrap();
    next.call("windowResume", &Value::Null).unwrap();
    assert_eq!(*heard.borrow(), [json!(7), json!(8)]);
    assert_eq!(
        next.call("windowSnapshot", &Value::Null).unwrap()["open"]
            .as_object()
            .unwrap()
            .len(),
        1
    );
}

thread_local! {
    static KEPT: RefCell<Option<EditorGui<Retained>>> = const { RefCell::new(None) };
    static PRESENTATION: RefCell<Option<crate::UIPresentation>> = const { RefCell::new(None) };
}
#[derive(Default)]
pub(super) struct Retained;
#[editor_window(id = "retained", instances = "Multiple")]
impl EditorWindow for Retained {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        KEPT.with(|kept| *kept.borrow_mut() = Some(gui.clone()));
        Ok(())
    }
}
#[acacia_script_rs::script::editor::menu_item("Tests/Remember Presentation")]
fn remember_presentation() {
    KEPT.with(|kept| {
        PRESENTATION
            .with(|held| *held.borrow_mut() = Some(kept.borrow().as_ref().unwrap().presentation().unwrap().unwrap()))
    });
}
#[acacia_script_rs::script::editor::menu_item("Tests/Stale Presentation")]
fn stale_presentation() {
    PRESENTATION.with(|held| {
        assert!(matches!(
            held.borrow().as_ref().unwrap().is_mounted(),
            Err(crate::UIPresentationError::Remounted)
        ))
    });
}
#[acacia_script_rs::script::editor::menu_item("Tests/Retired Gui")]
fn check_retired_gui() {
    KEPT.with(|kept| assert!(kept.borrow().as_ref().unwrap().request_repaint().is_err()));
}

pub(super) fn retired_gui() -> (EditorPluginSession, EditorGui<Retained>) {
    let session = EditorPluginSession::new(|_, _| Ok(Value::Null));
    session.call("windowOpen", &json!("retained")).unwrap();
    let gui = KEPT.with(|kept| kept.borrow_mut().take()).unwrap();
    session.call("windowRetire", &json!("retained")).unwrap();
    (session, gui)
}

#[test]
fn old_canvas_presentations_and_retired_gui_handles_cannot_write() {
    use crate::native::{HostRequest, PresentationOperation};
    use crate::ui::{
        UIActionBatch, UIActionCursor, UIMessageRootKind, UIMessageWriter, UIOptionActionReadError, UISliceRef,
    };
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation {
            operation: PresentationOperation::ReadActions { .. },
            ..
        } => {
            count.set(count.get() + 1);
            let bytes = UIMessageWriter::new(UIMessageRootKind::ActionBatch)
                .finish(&UIActionBatch {
                    first_cursor: UIActionCursor::new(0),
                    next_cursor: UIActionCursor::new(0),
                    error: UIOptionActionReadError::none(),
                    events: UISliceRef::EMPTY,
                })
                .unwrap();
            Ok(json!(bytes))
        }
        _ => panic!("a stale presentation reached the host"),
    });
    session.call("windowOpen", &json!("retained")).unwrap();
    session.call("windowPresent", &json!({"retained": 1})).unwrap();
    session
        .call("command", &json!("menu:Tests/Remember Presentation"))
        .unwrap();
    session.call("windowPresent", &json!({"retained": 2})).unwrap();
    session
        .call("command", &json!("menu:Tests/Stale Presentation"))
        .unwrap();
    assert_eq!(calls.get(), 2);
    session.call("windowRetire", &json!("retained")).unwrap();
    session.call("command", &json!("menu:Tests/Retired Gui")).unwrap();
    KEPT.with(|kept| kept.borrow_mut().take());
    PRESENTATION.with(|held| held.borrow_mut().take());
}

thread_local! {
    static PRESENCE_GUI: RefCell<Option<EditorGui<Presence>>> = const { RefCell::new(None) };
}
#[derive(Default)]
struct Presence;
#[editor_window(id = "presence", instances = "Multiple")]
impl EditorWindow for Presence {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        PRESENCE_GUI.with(|kept| *kept.borrow_mut() = Some(gui.clone()));
        Ok(())
    }
}
fn presence() -> Result<Option<crate::UIPresentation>, crate::EditorGuiError> {
    PRESENCE_GUI.with(|kept| kept.borrow().as_ref().unwrap().presentation())
}
#[acacia_script_rs::script::editor::menu_item("Tests/Presence Unmounted")]
fn presence_unmounted() {
    assert!(presence().unwrap().is_none());
}
#[acacia_script_rs::script::editor::menu_item("Tests/Presence Mounted")]
fn presence_mounted() {
    assert!(presence().unwrap().is_some());
}
#[acacia_script_rs::script::editor::menu_item("Tests/Presence Retired")]
fn presence_retired() {
    assert!(presence().is_err());
}

#[test]
fn presentation_is_absent_before_the_canvas_mounts_present_after_and_an_error_once_retired() {
    use crate::native::{HostRequest, PresentationOperation};
    use crate::ui::{
        UIActionBatch, UIActionCursor, UIMessageRootKind, UIMessageWriter, UIOptionActionReadError, UISliceRef,
    };
    let session = EditorPluginSession::with_transport(|request| match request {
        HostRequest::ClaimToken => Ok(json!(20)),
        HostRequest::Presentation {
            operation: PresentationOperation::ReadActions { .. },
            ..
        } => {
            let bytes = UIMessageWriter::new(UIMessageRootKind::ActionBatch)
                .finish(&UIActionBatch {
                    first_cursor: UIActionCursor::new(0),
                    next_cursor: UIActionCursor::new(0),
                    error: UIOptionActionReadError::none(),
                    events: UISliceRef::EMPTY,
                })
                .unwrap();
            Ok(json!(bytes))
        }
        _ => Err("unexpected host request".into()),
    });
    session.call("windowOpen", &json!("presence")).unwrap();
    session
        .call("command", &json!("menu:Tests/Presence Unmounted"))
        .unwrap();
    session.call("windowPresent", &json!({"presence": 1})).unwrap();
    session.call("command", &json!("menu:Tests/Presence Mounted")).unwrap();
    session.call("windowRetire", &json!("presence")).unwrap();
    session.call("command", &json!("menu:Tests/Presence Retired")).unwrap();
    PRESENCE_GUI.with(|kept| kept.borrow_mut().take());
    let snapshot = session.call("windowSnapshot", &Value::Null).unwrap();
    assert_eq!(snapshot["failures"], json!([]), "{snapshot}");
    session.shutdown();
}

static DROPPED_ACTIONS: AtomicU32 = AtomicU32::new(0);
static DROPPED_WINDOWS: AtomicU32 = AtomicU32::new(0);
struct ActionDrop(EditorGui<DropWindow>);
impl Drop for ActionDrop {
    fn drop(&mut self) {
        DROPPED_ACTIONS.fetch_add(1, Ordering::Relaxed);
        assert!(self.0.on_action("resurrect", |_, _, _| Ok(())).is_err());
        panic!("fixture action drop failed");
    }
}
#[derive(Default)]
struct DropWindow;
impl Drop for DropWindow {
    fn drop(&mut self) {
        DROPPED_WINDOWS.fetch_add(1, Ordering::Relaxed);
        panic!("fixture window drop failed");
    }
}
#[editor_window(id = "drop.window")]
impl EditorWindow for DropWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let marker = ActionDrop(gui.clone());
        let cycle = gui.clone();
        gui.on_action("cycle", move |_, _, _| {
            let _keep = (&marker, &cycle);
            Ok(())
        })?;
        Ok(())
    }
}
#[test]
fn retiring_breaks_gui_cycles_and_isolates_failing_destructors() {
    let session = EditorPluginSession::new(|_, _| Ok(Value::Null));
    session.call("windowOpen", &json!("drop.window")).unwrap();
    session.call("windowRetire", &json!("drop.window")).unwrap();
    let snapshot = session.call("windowSnapshot", &Value::Null).unwrap();
    assert!(snapshot["open"].as_object().unwrap().is_empty());
    assert_eq!(DROPPED_ACTIONS.load(Ordering::Relaxed), 1);
    assert_eq!(DROPPED_WINDOWS.load(Ordering::Relaxed), 1);
    let failures = snapshot["failures"].as_array().unwrap();
    assert!(
        failures
            .iter()
            .any(|failure| failure.as_str().unwrap().contains("action drop failed"))
    );
    assert!(
        failures
            .iter()
            .any(|failure| failure.as_str().unwrap().contains("window drop failed"))
    );
}

thread_local! {
    static OPENED_ASSETS: RefCell<Vec<(String, String)>> = const { RefCell::new(vec![]) };
}
#[derive(Default)]
struct AssetWindow;
#[editor_window(id = "asset.window", opens = [("Swatch", "acaciadata", 0)])]
impl EditorWindow for AssetWindow {
    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OPENED_ASSETS.with_borrow_mut(|opened| opened.push((asset.to_owned(), path.to_owned())));
        Ok(())
    }
}
#[test]
fn an_open_window_receives_the_asset_and_a_closed_one_refuses_it() {
    let session = EditorPluginSession::new(|_, _| Ok(Value::Null));
    let opened = json!({"id": "asset.window", "asset": "asset-1", "path": "assets/a.acaciadata"});
    assert!(matches!(
        session.call("windowAssetOpened", &opened),
        Err(crate::EditorSessionError::WindowNotOpen { id }) if id == "asset.window"
    ));
    session.call("windowOpen", &json!("asset.window")).unwrap();
    session.call("windowAssetOpened", &opened).unwrap();
    assert_eq!(
        OPENED_ASSETS.with_borrow(Clone::clone),
        [("asset-1".to_owned(), "assets/a.acaciadata".to_owned())]
    );
    assert!(matches!(
        session.call("windowAssetOpened", &json!({"id": "asset.window"})),
        Err(crate::EditorSessionError::MissingArgument { name: "asset id" })
    ));
    session.call("windowRetire", &json!("asset.window")).unwrap();
}

#[acacia_script_rs::script::editor::menu_item("Tests/Record Open Windows")]
fn record_open_windows() {
    let open = crate::EditorWindowRegistry::get_open_windows().unwrap();
    OPENED_ASSETS.with_borrow_mut(|log| log.push(("open".to_owned(), open.join(","))));
}

#[test]
fn get_open_windows_lists_currently_open_window_ids() {
    OPENED_ASSETS.with_borrow_mut(Vec::clear);
    let session = EditorPluginSession::new(|_, _| Ok(Value::Null));
    session.call("windowOpen", &json!("asset.window")).unwrap();
    session
        .call("command", &json!("menu:Tests/Record Open Windows"))
        .unwrap();
    let entries = OPENED_ASSETS.with_borrow(Clone::clone);
    assert!(
        entries
            .iter()
            .any(|(kind, list)| kind == "open" && list.contains("asset.window")),
        "{entries:?}"
    );
    session.call("windowRetire", &json!("asset.window")).unwrap();
}
