//! What each kind of reader of the action stream is handed when the stream has
//! moved on without it.

use crate::native::{HostRequest, PresentationOperation};
use crate::ui::{
    UiActionBatch, UiActionCursor, UiActionCursorOverrun, UiActionEvent, UiActionModifiers,
    UiActionPayload, UiActionPayloadData, UiActionReadError, UiActionReadErrorData, UiElementId,
    UiEventId, UiEventPhase, UiMessageRootKind, UiMessageWriter, UiOptionActionReadError,
    UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId, UiPointerType, UiSliceRef,
    UiUnitScalar,
};
use crate::{
    ComponentEditor, EditorGui, EditorPluginSession, EditorWindow, InspectorGui, SettingsPage,
    UiAction, Value, component_editor, editor_window, json,
};
use std::{cell::RefCell, rc::Rc};

const CONTROLS: [&str; 4] = ["early", "kept", "late", "refused"];

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn hear(action: UiAction<'_>) -> Result<(), String> {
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
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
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
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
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
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), String> {
        for id in CONTROLS {
            gui.on_action(id, |_, _, action| hear(action))?;
        }
        Ok(())
    }
}

/// The retained stream a reader reads, answering as `UiActionStream::read` does.
struct Stream {
    oldest: u64,
    next: u64,
    actions: Vec<(u64, &'static str)>,
}

impl Stream {
    fn holding(oldest: u64, next: u64, actions: &[(u64, &'static str)]) -> Self {
        Self {
            oldest,
            next,
            actions: actions.to_vec(),
        }
    }

    fn read(&self, cursor: u64) -> Vec<u8> {
        if cursor > self.next {
            return self.refused(cursor, UiActionReadErrorData::InvalidCursor);
        }
        if cursor < self.oldest {
            let overrun = UiActionCursorOverrun {
                oldest_available: UiActionCursor::new(self.oldest),
                oldest_frame: 1,
            };
            return self.refused(cursor, UiActionReadErrorData::CursorOverrun(overrun));
        }
        let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
        let events: Vec<_> = self
            .actions
            .iter()
            .filter(|(sequence, _)| *sequence >= cursor)
            .map(|(sequence, id)| click(&mut writer, *sequence, id))
            .collect();
        let events = writer.push_list(&events).unwrap();
        writer
            .finish(&UiActionBatch {
                first_cursor: UiActionCursor::new(cursor),
                next_cursor: UiActionCursor::new(self.next),
                error: UiOptionActionReadError::none(),
                events,
            })
            .unwrap()
    }

    fn refused(&self, cursor: u64, error: UiActionReadErrorData) -> Vec<u8> {
        UiMessageWriter::new(UiMessageRootKind::ActionBatch)
            .finish(&UiActionBatch {
                first_cursor: UiActionCursor::new(cursor),
                next_cursor: UiActionCursor::new(self.next),
                error: UiOptionActionReadError::some(UiActionReadError::new(error)),
                events: UiSliceRef::EMPTY,
            })
            .unwrap()
    }
}

fn click(writer: &mut UiMessageWriter, sequence: u64, id: &str) -> UiActionEvent {
    let facts = UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ONE,
        click_count: 1,
    };
    let mut event = UiActionEvent::new(
        1,
        sequence,
        1,
        UiElementId::new(1, 1),
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts)),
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
                &json!([{"id": "section", "node": "node", "componentType": "tests.action.reads"}]),
            ),
        }
        .unwrap();
    }

    fn present(self, session: &EditorPluginSession) {
        match self {
            Self::Window => session.call("windowPresent", &json!({"test.action.reads": 1})),
            Self::SettingsPage => {
                let shown = session.call("settingsSnapshot", &Value::Null).unwrap();
                session.call(
                    "settingsPresent",
                    &json!({"instance": shown["instance"], "canvas": 1}),
                )
            }
            Self::Inspector => session.call("inspectorPresent", &json!({"section": 1})),
        }
        .unwrap();
    }

    fn failures(self, session: &EditorPluginSession) -> Vec<String> {
        let failures = match self {
            Self::Window => {
                session.call("windowSnapshot", &Value::Null).unwrap()["failures"].clone()
            }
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
        let stream = Rc::new(RefCell::new(Stream::holding(
            5,
            7,
            &[(5, "kept"), (6, "late")],
        )));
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
        assert!(
            failures[0].contains("never issued"),
            "{reader:?}: {failures:?}"
        );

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
