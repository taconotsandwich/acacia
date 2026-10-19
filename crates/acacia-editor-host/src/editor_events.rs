//! What editor code hears from the editor. The play-mode hooks run at the
//! moment Play starts or stops; the `EditorEvents` notifications follow once
//! a change is complete, after the session thread served the message or tick
//! that made it.
//!
//! The editor tells the code about changes it observes in the session, not
//! about the commands that made them, so every way of changing the
//! selection, the open world, the undo history or the play state is covered
//! and each change is told once.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor::EditorTransactionId;

/// A play-mode hook: the attribute editor code puts on a static method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayModeHook {
    /// `[OnExitingEditMode]`: Play is about to start.
    ExitingEditMode,
    /// `[OnExitingPlayMode]`: Play is about to stop.
    ExitingPlayMode,
    /// `[OnEnteringEditMode]`: Play has stopped.
    EnteringEditMode,
}

impl PlayModeHook {
    pub fn name(self) -> &'static str {
        match self {
            Self::ExitingEditMode => "exitingEditMode",
            Self::ExitingPlayMode => "exitingPlayMode",
            Self::EnteringEditMode => "enteringEditMode",
        }
    }
}

/// One `EditorEvents` notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// The play mode is now `Edit`, `Playing` or `Paused`.
    PlayModeChanged(&'static str),
    /// The open world's project-relative path, empty when none is open.
    WorldChanged(String),
    /// The world-node selection changed.
    SelectionChanged {
        previous: Vec<String>,
        current: Vec<String>,
    },
    /// A change was recorded, undone or redone.
    UndoChanged,
}

impl EditorEvent {
    pub fn to_json(&self) -> String {
        match self {
            Self::PlayModeChanged(state) => {
                serde_json::json!({ "kind": "playModeChanged", "state": state })
            }
            Self::WorldChanged(path) => serde_json::json!({ "kind": "worldChanged", "path": path }),
            Self::SelectionChanged { previous, current } => serde_json::json!({
                "kind": "selectionChanged",
                "previous": previous,
                "current": current,
            }),
            Self::UndoChanged => serde_json::json!({ "kind": "undoChanged" }),
        }
        .to_string()
    }
}

/// The loaded editor code that hooks run in and events go to.
pub trait EditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), String>;
    fn raise(&self, event: &EditorEvent) -> Result<(), String>;
}

/// The CoreCLR editor session.
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
pub struct ManagedEditorCode;

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
impl EditorCode for ManagedEditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), String> {
        crate::managed_editor::run_play_mode_hooks(hook.name()).map_err(|error| error.to_string())
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), String> {
        crate::managed_editor::raise_editor_event(&event.to_json())
            .map_err(|error| error.to_string())
    }
}

/// The part of the session the code was last told about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Observed {
    play_mode: &'static str,
    world: String,
    selection: Vec<String>,
    history: (Option<EditorTransactionId>, Option<EditorTransactionId>),
}

impl Observed {
    fn of(session: &EditorSession) -> Self {
        Self {
            play_mode: session.play_session_state().editor_mode_name(),
            world: session.world_document_path().unwrap_or_default().to_owned(),
            selection: session.selected_node_ids().to_vec(),
            history: session.undo_history_head(),
        }
    }

    fn changes(&self, next: &Self) -> Vec<EditorEvent> {
        let mut events = Vec::new();
        if self.play_mode != next.play_mode {
            events.push(EditorEvent::PlayModeChanged(next.play_mode));
        }
        if self.world != next.world {
            events.push(EditorEvent::WorldChanged(next.world.clone()));
        }
        if self.selection != next.selection {
            events.push(EditorEvent::SelectionChanged {
                previous: self.selection.clone(),
                current: next.selection.clone(),
            });
        }
        if self.history != next.history {
            events.push(EditorEvent::UndoChanged);
        }
        events
    }
}

/// Connects the editor to the editor code that is loaded. With none
/// connected, hooks and events go nowhere and nothing is observed.
#[derive(Default)]
pub struct EditorEvents {
    connected: RefCell<Option<(Rc<dyn EditorCode>, Observed)>>,
}

impl EditorEvents {
    /// Hooks and events go to `code` from now on; it hears about changes
    /// made after this point.
    pub fn connect(&self, code: Rc<dyn EditorCode>, session: &EditorSession) {
        *self.connected.borrow_mut() = Some((code, Observed::of(session)));
    }

    pub fn disconnect(&self) {
        self.connected.borrow_mut().take();
    }

    /// Run one kind of play-mode hook. Hooks call back into the editor, so
    /// no session borrow may be held.
    pub fn run_hooks(&self, hook: PlayModeHook, session: &RefCell<EditorSession>) {
        let Some(code) = self.code() else {
            return;
        };
        if let Err(error) = code.run_hooks(hook) {
            session.borrow_mut().push_console_entry(ConsoleEntry::error(
                format!("Editor {} hooks failed: {error}", hook.name()),
                "editor extensions",
            ));
        }
    }

    /// Tell the code what changed since it last heard, in a fixed order:
    /// play mode, world, selection, undo. Handlers call back into the
    /// editor, so no session borrow may be held. A change a handler makes is
    /// told on the next delivery.
    pub fn deliver(&self, session: &RefCell<EditorSession>) {
        let (code, events) = {
            let mut connected = self.connected.borrow_mut();
            let Some((code, observed)) = connected.as_mut() else {
                return;
            };
            let next = Observed::of(&session.borrow());
            let events = observed.changes(&next);
            *observed = next;
            (Rc::clone(code), events)
        };
        for event in events {
            if let Err(error) = code.raise(&event) {
                session.borrow_mut().push_console_entry(ConsoleEntry::error(
                    format!("Editor events could not reach the editor code: {error}"),
                    "editor extensions",
                ));
            }
        }
    }

    fn code(&self) -> Option<Rc<dyn EditorCode>> {
        self.connected
            .borrow()
            .as_ref()
            .map(|(code, _)| Rc::clone(code))
    }
}

#[cfg(test)]
#[path = "tests/editor_events.rs"]
pub(crate) mod tests;
