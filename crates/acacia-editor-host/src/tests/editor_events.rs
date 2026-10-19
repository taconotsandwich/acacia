use super::*;
use crate::test_play_backend::{session, Backend};

/// Editor code that writes down what it hears: each hook with the play
/// mode it ran in, and each event as the JSON the managed code receives. Its
/// validators disable the commands in `disabled`, and it counts the reads.
pub(crate) struct Recorder {
    session: Rc<RefCell<EditorSession>>,
    heard: RefCell<Vec<String>>,
    disabled: RefCell<Vec<String>>,
    menu_reads: Cell<usize>,
    fail: bool,
}

impl Recorder {
    pub(crate) fn new(session: &Rc<RefCell<EditorSession>>) -> Rc<Self> {
        Rc::new(Self::with_failures(session, false))
    }

    fn with_failures(session: &Rc<RefCell<EditorSession>>, fail: bool) -> Self {
        Self {
            session: Rc::clone(session),
            heard: RefCell::default(),
            disabled: RefCell::default(),
            menu_reads: Cell::new(0),
            fail,
        }
    }

    pub(crate) fn take(&self) -> Vec<String> {
        self.heard.take()
    }

    fn disable(&self, commands: &[&str]) {
        *self.disabled.borrow_mut() = commands.iter().map(|id| id.to_string()).collect();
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

    fn disabled_commands(&self) -> Result<Vec<String>, String> {
        self.menu_reads.set(self.menu_reads.get() + 1);
        if self.fail {
            return Err("a validator threw".into());
        }
        Ok(self.disabled.borrow().clone())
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
    let code = Rc::new(Recorder::with_failures(&session, true));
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
            "Editor menu validators could not be read: a validator threw",
        ]
    );
}

#[test]
fn menu_state_is_read_on_connect_after_any_change_and_after_a_command() {
    const BAKE: &str = "menu:Tools/Bake";
    let session = editor();
    session.borrow_mut().create_node();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    code.disable(&[BAKE]);
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    assert!(!events.command_enabled(BAKE));
    assert_eq!(code.menu_reads.get(), 1);

    code.disable(&[]);
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 1, "nothing changed");
    session.borrow_mut().clear_selection();
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 2);
    assert!(events.command_enabled(BAKE));

    events.invalidate_menu_state();
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 3, "one of its commands ran");

    // A command that opens another world and leaves the selection empty.
    code.disable(&[BAKE]);
    session
        .borrow_mut()
        .new_world(Some("assets/worlds/second.acacia".into()));
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 4, "the world changed");
    assert!(!events.command_enabled(BAKE));

    events.disconnect();
    assert!(events.command_enabled(BAKE), "no code, no validators");
}
