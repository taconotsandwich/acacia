use super::*;
use crate::test_play_backend::{session, Backend};

/// Editor code that writes down what it hears: each hook with the play
/// mode it ran in, and each event as the JSON the managed code receives.
pub(crate) struct Recorder {
    session: Rc<RefCell<EditorSession>>,
    heard: RefCell<Vec<String>>,
    fail: bool,
}

impl Recorder {
    pub(crate) fn new(session: &Rc<RefCell<EditorSession>>) -> Rc<Self> {
        Rc::new(Self {
            session: Rc::clone(session),
            heard: RefCell::default(),
            fail: false,
        })
    }

    pub(crate) fn take(&self) -> Vec<String> {
        self.heard.take()
    }
}

impl EditorCode for Recorder {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), String> {
        let mode = self
            .session
            .borrow()
            .play_session_state()
            .editor_mode_name();
        self.heard
            .borrow_mut()
            .push(format!("hook {} in {mode}", hook.name()));
        if self.fail {
            return Err("the hook threw".into());
        }
        Ok(())
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), String> {
        self.heard.borrow_mut().push(event.to_json());
        if self.fail {
            return Err("the session is gone".into());
        }
        Ok(())
    }
}

fn editor() -> Rc<RefCell<EditorSession>> {
    Rc::new(RefCell::new(session(Backend::default())))
}

#[test]
fn selection_change_raises_selection_changed_once() {
    let session = editor();
    session.borrow_mut().create_node();
    let node = session.borrow().selected_node_ids()[0].clone();
    session.borrow_mut().clear_selection();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    session.borrow_mut().select_node(&node);
    events.deliver(&session);
    events.deliver(&session);

    assert_eq!(
        code.take(),
        [
            EditorEvent::SelectionChanged {
                previous: Vec::new(),
                current: vec![node],
            }
            .to_json(),
            EditorEvent::UndoChanged.to_json(),
        ]
    );
}

#[test]
fn changes_are_told_in_order_and_only_to_connected_code() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    session.borrow_mut().create_node();
    events.deliver(&session);
    events.connect(code.clone(), &session.borrow());
    assert!(code.take().is_empty(), "connecting tells nothing");

    session
        .borrow_mut()
        .new_world(Some("assets/worlds/second.acacia".into()));
    session.borrow_mut().create_node();
    events.deliver(&session);
    let heard = code.take();
    let kinds: Vec<_> = heard
        .iter()
        .map(|event| {
            serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(kinds, ["worldChanged", "selectionChanged", "undoChanged"]);
    assert!(
        heard[0].contains("assets/worlds/second.acacia"),
        "{heard:?}"
    );

    events.disconnect();
    session.borrow_mut().create_node();
    events.deliver(&session);
    events.run_hooks(PlayModeHook::ExitingEditMode, &session);
    assert!(code.take().is_empty(), "disconnected code hears nothing");
}

#[test]
fn failures_reach_the_console() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Rc::new(Recorder {
        session: Rc::clone(&session),
        heard: RefCell::default(),
        fail: true,
    });
    events.connect(code, &session.borrow());

    events.run_hooks(PlayModeHook::ExitingPlayMode, &session);
    session.borrow_mut().create_node();
    events.deliver(&session);

    let messages: Vec<_> = session
        .borrow()
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| entry.message)
        .collect();
    assert_eq!(
        messages,
        [
            "Editor exitingPlayMode hooks failed: the hook threw",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
        ]
    );
}
