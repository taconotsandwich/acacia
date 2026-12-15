//! What each kind of reader of the action stream is handed when the stream has
//! moved on without it.

use crate::native::{HostRequest, PresentationOperation};
use crate::ui::{
    UIActionBatch, UIActionCursor, UIActionCursorOverrun, UIActionEvent, UIActionModifiers, UIActionPayload,
    UIActionPayloadData, UIActionReadError, UIActionReadErrorData, UIElementId, UIEventId, UIEventPhase,
    UIMessageRootKind, UIMessageWriter, UIOptionActionReadError, UIPointerButton, UIPointerButtons, UIPointerFacts,
    UIPointerId, UIPointerType, UISliceRef, UIUnitScalar, presentation,
};
use crate::{
    ComponentEditor, EditorGui, EditorPluginSession, EditorWindow, InspectorGui, SettingsPage, Value, component_editor,
    editor_window, json,
};
use std::{cell::RefCell, rc::Rc};

const CONTROLS: [&str; 4] = ["early", "kept", "late", "refused"];

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn hear(action: presentation::UIActionEvent<'_>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let id = action.authored_id()?.to_string();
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
            gui.on_action(id, |_, _, action| hear(action))?;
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
            gui.on_action(id, |_, _, action| hear(action))?;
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
            gui.on_action(id, |_, _, action| hear(action))?;
        }
        Ok(())
    }
}

/// The retained stream a reader reads, answering as `EngineEventQueue::read_ui_actions` does.
pub(super) struct Stream {
    oldest: u64,
    next: u64,
    actions: Vec<(u64, &'static str)>,
}

impl Stream {
    pub(super) fn holding(oldest: u64, next: u64, actions: &[(u64, &'static str)]) -> Self {
        Self {
            oldest,
            next,
            actions: actions.to_vec(),
        }
    }

    pub(super) fn read(&self, cursor: u64) -> Vec<u8> {
        if cursor > self.next {
            return self.refused(cursor, UIActionReadErrorData::InvalidCursor);
        }
        if cursor < self.oldest {
            let overrun = UIActionCursorOverrun {
                oldest_available: UIActionCursor::new(self.oldest),
                oldest_frame: 1,
            };
            return self.refused(cursor, UIActionReadErrorData::CursorOverrun(overrun));
        }
        let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
        let events: Vec<_> = self
            .actions
            .iter()
            .filter(|(sequence, _)| *sequence >= cursor)
            .map(|(sequence, id)| click(&mut writer, *sequence, id))
            .collect();
        finish_batch(writer, cursor, self.next, &events)
    }

    fn refused(&self, cursor: u64, error: UIActionReadErrorData) -> Vec<u8> {
        UIMessageWriter::new(UIMessageRootKind::ActionBatch)
            .finish(&UIActionBatch {
                first_cursor: UIActionCursor::new(cursor),
                next_cursor: UIActionCursor::new(self.next),
                error: UIOptionActionReadError::some(UIActionReadError::new(error)),
                events: UISliceRef::EMPTY,
            })
            .unwrap()
    }
}

pub(super) fn command_batch(cursor: u64, next: u64, actions: &[(u64, &str)]) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    let payload = UIActionPayload::new(UIActionPayloadData::Command(crate::ui::UIActionCommand {
        action: crate::ui::UIActionId::new(1),
        argument: crate::ui::UIOptionValue::none(),
    }));
    let events: Vec<_> = actions
        .iter()
        .filter(|(sequence, _)| *sequence >= cursor)
        .map(|(sequence, id)| {
            action_event(
                &mut writer,
                *sequence,
                id,
                UIEventId::Command.at(UIEventPhase::End),
                payload,
            )
        })
        .collect();
    finish_batch(writer, cursor, next, &events)
}

fn finish_batch(mut writer: UIMessageWriter, cursor: u64, next: u64, events: &[UIActionEvent]) -> Vec<u8> {
    let events = writer.push_list(events).unwrap();
    writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::new(cursor),
            next_cursor: UIActionCursor::new(next),
            error: UIOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

pub(super) fn click(writer: &mut UIMessageWriter, sequence: u64, id: &str) -> UIActionEvent {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ONE,
        click_count: 1,
    };
    action_event(
        writer,
        sequence,
        id,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionPayload::new(UIActionPayloadData::Pointer(facts)),
    )
}

fn action_event(
    writer: &mut UIMessageWriter,
    sequence: u64,
    id: &str,
    event: crate::ui::UIEventKey,
    payload: UIActionPayload,
) -> UIActionEvent {
    let mut event = UIActionEvent::new(
        1,
        sequence,
        1,
        UIElementId::new(1, 1),
        event,
        UIActionModifiers::EMPTY,
        payload,
    )
    .unwrap();
    event.authored_id = writer.push_str(id).unwrap();
    event
}

/// One kind of reader, opened on a session and presented on canvas 1.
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

fn session(stream: &Rc<RefCell<Stream>>) -> EditorPluginSession {
    let stream = stream.clone();
    EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation {
            operation: PresentationOperation::ReadActions { cursor },
            ..
        } => Ok(json!(stream.borrow().read(cursor))),
        _ => Err("the fixture host answers only action reads".into()),
    })
}

#[test]
fn a_reader_the_stream_outran_gets_what_is_retained_and_hears_of_the_loss() {
    for reader in READERS {
        let stream = Rc::new(RefCell::new(Stream::holding(0, 1, &[(0, "early")])));
        let session = session(&stream);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), ["early"], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");

        // The reader stalls while the stream retires everything after "early".
        *stream.borrow_mut() = Stream::holding(5, 7, &[(5, "kept"), (6, "late")]);
        reader.present(&session);
        assert_eq!(heard(), ["kept", "late"], "{reader:?}");
        let failures = reader.failures(&session);
        assert_eq!(failures.len(), 1, "{reader:?}: {failures:?}");
        assert!(failures[0].contains("retired"), "{reader:?}: {failures:?}");

        // Caught up: nothing is handed over twice, and nothing more is lost.
        reader.present(&session);
        assert_eq!(heard(), [] as [String; 0], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");
    }
}

#[test]
fn a_reader_that_has_read_nothing_yet_starts_at_the_live_edge_and_lost_nothing() {
    for reader in READERS {
        // What the stream retired or still holds was made before this reader.
        let stream = Rc::new(RefCell::new(Stream::holding(5, 7, &[(5, "kept"), (6, "late")])));
        let session = session(&stream);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), [] as [String; 0], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");

        *stream.borrow_mut() = Stream::holding(5, 8, &[(5, "kept"), (6, "late"), (7, "early")]);
        reader.present(&session);
        assert_eq!(heard(), ["early"], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");
    }
}

#[test]
fn a_cursor_the_stream_never_issued_is_reported_and_the_reader_recovers() {
    for reader in READERS {
        let stream = Rc::new(RefCell::new(Stream::holding(0, 9, &[(8, "early")])));
        let session = session(&stream);
        reader.open(&session);
        reader.present(&session);
        assert_eq!(heard(), ["early"], "{reader:?}");

        // A stream that restarted is behind every cursor it handed out before.
        *stream.borrow_mut() = Stream::holding(0, 2, &[(1, "kept")]);
        reader.present(&session);
        assert_eq!(heard(), [] as [String; 0], "{reader:?}");
        let failures = reader.failures(&session);
        assert_eq!(failures.len(), 1, "{reader:?}: {failures:?}");
        assert!(failures[0].contains("never issued"), "{reader:?}: {failures:?}");

        *stream.borrow_mut() = Stream::holding(0, 3, &[(1, "kept"), (2, "late")]);
        reader.present(&session);
        assert_eq!(heard(), ["late"], "{reader:?}");
        assert_eq!(reader.failures(&session), [] as [String; 0], "{reader:?}");
    }
}

#[test]
fn a_handler_that_fails_does_not_take_the_rest_of_its_batch_with_it() {
    for reader in READERS {
        let actions = [(0, "refused"), (1, "kept"), (2, "late")];
        let stream = Rc::new(RefCell::new(Stream::holding(0, 3, &actions)));
        let session = session(&stream);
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

#[derive(Default)]
struct DirectReadWindow;
#[editor_window(id = "test.action.reads.direct")]
impl EditorWindow for DirectReadWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.on_action("direct", |_, gui, _| {
            let ui = gui.presentation()?.unwrap();
            let raw = ui.read_actions(UIActionCursor::new(0))?;
            let parsed = crate::ui::UIMessage::parse(&raw).unwrap();
            let batch = parsed.root::<UIActionBatch>().unwrap();
            assert_eq!(batch.next_cursor.value(), 1);
            HEARD.with(|h| h.borrow_mut().push("direct-ok".into()));
            Ok(())
        })?;
        Ok(())
    }
}

#[derive(Default)]
struct DirectReadInspector;
#[component_editor("tests.action.reads.direct")]
impl ComponentEditor for DirectReadInspector {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.on_action("direct", |_, gui, _| {
            let ui = gui.presentation()?.unwrap();
            let raw = ui.read_actions(UIActionCursor::new(0))?;
            assert!(!raw.is_empty());
            HEARD.with(|h| h.borrow_mut().push("inspector-ok".into()));
            Ok(())
        })?;
        Ok(())
    }
}

#[test]
fn presentation_read_actions_passes_owner_instance_and_returns_batch_bytes() {
    let seen_instances = Rc::new(RefCell::new(Vec::new()));
    let instances = Rc::clone(&seen_instances);
    let sent_win = Rc::new(std::cell::Cell::new(false));
    let sent_insp = Rc::new(std::cell::Cell::new(false));
    let w_flag = Rc::clone(&sent_win);
    let i_flag = Rc::clone(&sent_insp);

    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(42)),
        HostRequest::Presentation {
            owner,
            instance,
            operation: PresentationOperation::ReadActions { cursor },
            ..
        } => {
            instances.borrow_mut().push((format!("{owner:?}"), instance));
            let is_win = format!("{owner:?}").contains("Window");
            let flag = if is_win { &w_flag } else { &i_flag };
            let bytes = if flag.replace(true) {
                Stream::holding(1, 1, &[]).read(cursor)
            } else {
                Stream::holding(0, 1, &[(0, "direct")]).read(cursor)
            };
            Ok(json!(bytes))
        }
        _ => Ok(json!(null)),
    });

    session.call("windowOpen", &json!("test.action.reads.direct")).unwrap();
    session
        .call("windowPresent", &json!({"test.action.reads.direct": 1}))
        .unwrap();

    let section =
        json!({"id": "sec-direct", "node": "node", "nodes": ["node"], "componentType": "tests.action.reads.direct"});
    session.call("inspectorShow", &json!([section])).unwrap();
    session.call("inspectorPresent", &json!({"sec-direct": 1})).unwrap();

    assert_eq!(heard(), ["direct-ok", "inspector-ok"]);
    assert!(!seen_instances.borrow().is_empty());
    assert!(seen_instances.borrow().iter().all(|(_, inst)| *inst == 42));
    assert!(seen_instances.borrow().iter().any(|(o, _)| o.contains("Window")));
    assert!(seen_instances.borrow().iter().any(|(o, _)| o.contains("Inspector")));
    session.shutdown();
}

#[derive(Debug, PartialEq, Eq)]
struct AuthorActionError(u32);

impl std::fmt::Display for AuthorActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "author action error {}", self.0)
    }
}

impl std::error::Error for AuthorActionError {}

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
    let bytes = Stream::holding(0, 1, &[(0, "run")]).read(0);
    let parsed = crate::ui::UIMessage::parse(&bytes).unwrap();
    let batch = parsed.root::<UIActionBatch>().unwrap();
    let event = parsed.list(batch.events).unwrap()[0];
    let action = presentation::UIActionEvent { event, message: parsed };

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

        let err = gui.dispatch(&mut (), action).unwrap_err();
        assert!(matches!(
            err,
            EditorSessionError::Callback(ref inner)
                if inner.downcast_ref::<AuthorActionError>() == Some(&AuthorActionError(42))
        ));

        surface.active.set(false);
        let retired = gui.dispatch(&mut (), action).unwrap_err();
        assert!(matches!(
            retired,
            EditorSessionError::EditorGui(EditorGuiError::SurfaceRetired)
        ));
    });
}
