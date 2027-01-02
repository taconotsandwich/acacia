//! How windows, settings pages, and inspectors receive forwarded UI events.

use crate::native::{HostRequest, PresentationOperation, PresentationUIEvent};
use crate::{
    ComponentEditor, EditorGui, EditorPluginSession, EditorWindow, InspectorGui, SettingsPage, Value, component_editor,
    editor_window, json,
};
use acacia_core::engine::EntityBits;
use acacia_ui_api::{
    UIActionCommand, UIActionId, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIDispatchPhase, UIEvent,
    UIEventId, UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
};
use std::{cell::RefCell, rc::Rc};

const CONTROLS: [&str; 4] = ["early", "kept", "late", "refused"];

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn hear(event: &UIEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let id = event.authored_id().to_owned();
    let refused = id == "refused";
    HEARD.with(|heard| heard.borrow_mut().push(id));
    if refused {
        return Err("the fixture handler refused the action".into());
    }
    Ok(())
}

fn heard() -> Vec<String> {
    HEARD.with(|heard| std::mem::take(&mut *heard.borrow_mut()))
}

#[derive(Default)]
struct ReadingWindow;
#[editor_window(id = "test.action.reads")]
impl EditorWindow for ReadingWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for id in CONTROLS {
            gui.on_action(id, |_, _, event| hear(event))?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct ReadingPage;
#[crate::settings_page("Tests/Action Reads")]
impl SettingsPage for ReadingPage {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for id in CONTROLS {
            gui.on_action(id, |_, _, event| hear(event))?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct ReadingInspector;
#[component_editor("tests.action.reads")]
impl ComponentEditor for ReadingInspector {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for id in CONTROLS {
            gui.on_action(id, |_, _, event| hear(event))?;
        }
        Ok(())
    }
}

fn wire_event(sequence: u64, id: &str, key: UIEventKey, payload: UIActionPayload) -> PresentationUIEvent {
    let target = acacia_core::Entity::new(1, 1);
    let canvas = acacia_core::Entity::new(1, 0);
    let event = acacia_ui_api::engine::event_from_action(acacia_ui_api::engine::UIActionEventInit {
        canvas,
        frame: 1,
        sequence,
        window: acacia_core::engine::window_id_from_raw(1),
        target,
        current_target: target,
        dispatch_phase: UIDispatchPhase::Target,
        key,
        modifiers: UIActionModifiers::NONE,
        authored_id: id.to_owned(),
        collection_view: None,
        collection_key: None,
        payload: payload.data(),
    })
    .unwrap();
    let wire = acacia_ui_api::event_codec::encode_ui_event(&event).unwrap();
    PresentationUIEvent {
        frame: 1,
        sequence,
        wire,
    }
}

pub(super) fn click_wire(sequence: u64, id: &str) -> PresentationUIEvent {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 1.0,
        click_count: 1,
    };
    wire_event(
        sequence,
        id,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionPayload::new(UIActionPayloadData::Pointer(facts)),
    )
}

pub(super) fn command_wire(sequence: u64, id: &str) -> PresentationUIEvent {
    wire_event(
        sequence,
        id,
        UIEventId::Command.at(UIEventPhase::End),
        UIActionPayload::new(UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::new(1),
            argument: None,
        })),
    )
}

#[derive(Clone, Copy, Debug)]
enum Reader {
    Window,
    SettingsPage,
    Inspector,
}

const READERS: [Reader; 3] = [Reader::Window, Reader::SettingsPage, Reader::Inspector];

impl Reader {
    fn open(self, session: &EditorPluginSession) {
        match self {
            Self::Window => session.call("windowOpen", &json!("test.action.reads")),
            Self::SettingsPage => session.call("settingsShow", &json!("Tests/Action Reads")),
            Self::Inspector => session.call(
                "inspectorShow",
                &json!([{"id": "section", "node": "node", "nodes": ["node"], "componentType": "tests.action.reads"}]),
            ),
        }
        .unwrap();
    }

    fn present(self, session: &EditorPluginSession) {
        match self {
            Self::Window => session.call("windowPresent", &json!({"test.action.reads": 1})),
            Self::SettingsPage => {
                let shown = session.call("settingsSnapshot", &Value::Null).unwrap();
                session.call("settingsPresent", &json!({"instance": shown["instance"], "canvas": 1}))
            }
            Self::Inspector => session.call("inspectorPresent", &json!({"section": 1})),
        }
        .unwrap();
    }

    fn failures(self, session: &EditorPluginSession) -> Vec<String> {
        let failures = match self {
            Self::Window => session.call("windowSnapshot", &Value::Null).unwrap()["failures"].clone(),
            Self::SettingsPage => session.call("panelFailures", &Value::Null).unwrap(),
            Self::Inspector => session.call("inspectorFailures", &Value::Null).unwrap(),
        };
        serde_json::from_value(failures).unwrap()
    }
}

fn session(pending: &Rc<RefCell<Vec<PresentationUIEvent>>>) -> EditorPluginSession {
    let pending = pending.clone();
    EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation {
            operation: PresentationOperation::TakeEvents,
            ..
        } => {
            let drained = std::mem::take(&mut *pending.borrow_mut());
            Ok(json!(drained))
        }
        _ => Err(acacia_editor_protocol::EditorHostError {
            kind: acacia_editor_protocol::EditorHostErrorKind::HostFailure,
            message: "the fixture host answers only event drains".into(),
        }),
    })
}

#[test]
fn events_are_delivered_once_in_order_across_windows_pages_and_inspectors() {
    for reader in READERS {
        let pending = Rc::new(RefCell::new(vec![click_wire(0, "early"), click_wire(1, "kept")]));
        let session = session(&pending);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), ["early", "kept"], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");

        reader.present(&session);
        assert_eq!(heard(), [] as [String; 0], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");
    }
}

#[test]
fn a_handler_that_fails_does_not_take_the_rest_of_its_batch_with_it() {
    for reader in READERS {
        let pending = Rc::new(RefCell::new(vec![
            click_wire(0, "refused"),
            click_wire(1, "kept"),
            click_wire(2, "late"),
        ]));
        let session = session(&pending);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), ["refused", "kept", "late"], "{reader:?}");
        let failures = reader.failures(&session);
        assert_eq!(failures.len(), 1, "{reader:?}: {failures:?}");
        assert!(failures[0].contains("refused"), "{reader:?}: {failures:?}");

        reader.present(&session);
        assert_eq!(heard(), [] as [String; 0], "{reader:?}");
    }
}

#[test]
fn an_event_that_cannot_be_read_is_reported_and_the_rest_of_its_batch_still_runs() {
    for reader in READERS {
        let unreadable = PresentationUIEvent {
            frame: 1,
            sequence: 1,
            wire: Vec::new(),
        };
        let pending = Rc::new(RefCell::new(vec![
            click_wire(0, "early"),
            unreadable,
            click_wire(2, "late"),
        ]));
        let session = session(&pending);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), ["early", "late"], "{reader:?}");
        let failures = reader.failures(&session);
        assert_eq!(failures.len(), 1, "{reader:?}: {failures:?}");
        assert!(
            failures[0].contains("UI event 1 of frame 1 could not be read: "),
            "{reader:?}: {failures:?}"
        );
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("author action error {0}")]
struct AuthorActionError(u32);

#[test]
fn dispatch_preserves_author_error_and_gui_error_typed() {
    use crate::{
        EditorContext, EditorGuiError, EditorSessionError,
        gui::{GuiOwner, GuiState, Surface},
        native::GuiTarget,
        plugins::PluginScope,
    };

    let context = EditorContext::scoped(
        Rc::new(|request| match request {
            HostRequest::ClaimToken => Ok(json!(7)),
            _ => Ok(Value::Null),
        }),
        PluginScope::default(),
        None,
    );
    let item = click_wire(0, "run");
    let event = item
        .decode(crate::gui::entity_to_wire(acacia_core::Entity::new(1, 0)))
        .unwrap();

    context.with(|| {
        let surface = Surface::new(
            context.clone(),
            GuiTarget::Overlay {
                viewport: "main".into(),
                id: "dispatch.test".into(),
            },
        )
        .unwrap();
        let gui: EditorGui<()> = EditorGui::for_owner(GuiOwner::Surface(surface.clone()), Rc::new(GuiState::default()));
        gui.on_action("run", |_, _, _| Err(Box::new(AuthorActionError(42))))
            .unwrap();

        let err = gui.dispatch(&mut (), &event).unwrap_err();
        assert!(matches!(
            err,
            EditorSessionError::Callback(ref inner)
                if inner.downcast_ref::<AuthorActionError>() == Some(&AuthorActionError(42))
        ));

        surface.active.set(false);
        let retired = gui.dispatch(&mut (), &event).unwrap_err();
        assert!(matches!(
            retired,
            EditorSessionError::EditorGui(EditorGuiError::SurfaceRetired)
        ));
    });
}

#[derive(Default)]
struct MountedWindow;
#[editor_window(id = "test.mounted.window")]
impl EditorWindow for MountedWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.on_mounted(|_, _, _| {
            HEARD.with(|heard| heard.borrow_mut().push("window.mounted".into()));
            Ok(())
        })?;
        Ok(())
    }
}

#[derive(Default)]
struct MountedPage;
#[crate::settings_page("Tests/Mounted Page")]
impl SettingsPage for MountedPage {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.on_mounted(|_, _, _| {
            HEARD.with(|heard| heard.borrow_mut().push("page.mounted".into()));
            Ok(())
        })?;
        Ok(())
    }
}

#[test]
fn on_mounted_fires_once_per_canvas_for_windows_and_settings_pages() {
    let pending = Rc::new(RefCell::new(Vec::new()));
    let session = session(&pending);
    session.call("windowOpen", &json!("test.mounted.window")).unwrap();
    session
        .call("windowPresent", &json!({"test.mounted.window": 3}))
        .unwrap();
    session
        .call("windowPresent", &json!({"test.mounted.window": 3}))
        .unwrap();
    session
        .call("windowPresent", &json!({"test.mounted.window": 4}))
        .unwrap();
    assert_eq!(heard(), ["window.mounted", "window.mounted"]);

    session.call("settingsShow", &json!("Tests/Mounted Page")).unwrap();
    let shown = session.call("settingsSnapshot", &Value::Null).unwrap();
    session
        .call("settingsPresent", &json!({"instance": shown["instance"], "canvas": 5}))
        .unwrap();
    session
        .call("settingsPresent", &json!({"instance": shown["instance"], "canvas": 5}))
        .unwrap();
    session
        .call("settingsPresent", &json!({"instance": shown["instance"], "canvas": 6}))
        .unwrap();
    assert_eq!(heard(), ["page.mounted", "page.mounted"]);
    assert!(session.shutdown().is_empty());
}
