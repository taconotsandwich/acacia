//! What editor code hears from the editor. The play-mode hooks run at the
//! moment Play starts or stops; the `EditorEvents` notifications follow once
//! a change is complete, after the session thread served the message or tick
//! that made it.
//!
//! The editor tells the code about changes it observes in the session, not
//! about the commands that made them, so every way of changing the
//! selection, the open world, the undo history or the play state is covered
//! and each change is told once.
//!
//! The same deliveries keep the menu state: which commands the code's
//! `[MenuItem(Validate = true)]` validators disable. It is read again when
//! the code connects, after any change the code is told about, and after one
//! of its commands ran. Every menu command that changes the editor makes such
//! a change, so the state is read again after any of them.
//!
//! A player build runs the code's build processors: the preprocessors before
//! it starts, the postprocessors after it ended. An import runs the code's
//! asset postprocessors once its assets are in the asset database. The build
//! and asset events follow on the next delivery, after the observed changes.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_editor::EditorTransactionId;
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::events::EditorEventKind;

use crate::builds::{BuildStage, PlayerBuild, PlayerBuildReport};
use crate::import_watcher::ImportedAssetChanges;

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
#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    /// The play mode is now `Edit`, `Playing` or `Paused`.
    PlayModeChanged(&'static str),
    /// The open world's project-relative path, empty when none is open.
    WorldChanged(String),
    /// A structural edit, activation or rename changed the node hierarchy.
    HierarchyChanged,
    /// The world-node selection changed.
    SelectionChanged {
        previous: Vec<String>,
        current: Vec<String>,
    },
    /// A change was recorded, undone or redone.
    UndoChanged,
    /// The active terrain tool changed its point selection.
    Terrain2DPointSelectionChanged,
    /// The shared Tilemap3D brush changed.
    Tilemap3DBrushChanged,
    /// A player build passed its build preprocessors.
    BuildStarted(PlayerBuild),
    /// A player build ended, and its build postprocessors ran.
    BuildFinished(Box<PlayerBuildReport>),
    /// An import changed assets, and the asset postprocessors ran.
    AssetsChanged(ImportedAssetChanges),
    /// A console entry was pushed to the session.
    ConsoleEntryReceived { id: u64, entry: Box<ConsoleEntry> },
}

impl EditorEvent {
    pub fn event_kind(&self) -> EditorEventKind {
        match self {
            Self::PlayModeChanged(_) => EditorEventKind::PlayModeChanged,
            Self::WorldChanged(_) => EditorEventKind::WorldChanged,
            Self::HierarchyChanged => EditorEventKind::HierarchyChanged,
            Self::SelectionChanged { .. } => EditorEventKind::SelectionChanged,
            Self::UndoChanged => EditorEventKind::UndoChanged,
            Self::Terrain2DPointSelectionChanged => EditorEventKind::Terrain2DPointSelectionChanged,
            Self::Tilemap3DBrushChanged => EditorEventKind::Tilemap3DBrushChanged,
            Self::BuildStarted(_) => EditorEventKind::BuildStarted,
            Self::BuildFinished(_) => EditorEventKind::BuildFinished,
            Self::AssetsChanged(_) => EditorEventKind::AssetsChanged,
            Self::ConsoleEntryReceived { .. } => EditorEventKind::ConsoleEntryReceived,
        }
    }

    pub fn kind(&self) -> &'static str {
        self.event_kind().as_str()
    }

    pub fn to_json(&self) -> String {
        let kind = self.kind();
        match self {
            Self::PlayModeChanged(state) => {
                serde_json::json!({ "kind": kind, "state": state })
            }
            Self::WorldChanged(path) => serde_json::json!({ "kind": kind, "path": path }),
            Self::HierarchyChanged
            | Self::UndoChanged
            | Self::Terrain2DPointSelectionChanged
            | Self::Tilemap3DBrushChanged => serde_json::json!({ "kind": kind }),
            Self::SelectionChanged { previous, current } => serde_json::json!({
                "kind": kind,
                "previous": previous,
                "current": current,
            }),
            Self::BuildStarted(build) => {
                serde_json::json!({ "kind": kind, "build": build.to_json() })
            }
            Self::BuildFinished(report) => report.to_json("kind", kind),
            Self::AssetsChanged(changes) => serde_json::json!({
                "kind": kind,
                "changes": asset_changes_json(changes),
            }),
            Self::ConsoleEntryReceived { id, entry } => serde_json::json!({
                "kind": kind,
                "entry": console_entry_event_json(*id, entry),
            }),
        }
        .to_string()
    }
}

fn console_entry_event_json(id: u64, entry: &ConsoleEntry) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "timestamp": format_utc_rfc3339(entry.timestamp),
        "frame": entry.frame,
        "level": entry.level.event_label(),
        "category": entry.source,
        "message": entry.message,
        "source": entry.instance.as_deref().unwrap_or("editor"),
        "stackTrace": entry.stack_trace,
    })
}

/// Format a UTC wall-clock instant as RFC 3339 (ISO 8601 extended) with up to
/// 100-nanosecond tick precision matching .NET `DateTimeOffset`.
fn format_utc_rfc3339(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let unix_seconds = duration.as_secs();
    let subsec_ticks = duration.subsec_nanos() / 100;
    let (days, seconds) = (unix_seconds / 86_400, unix_seconds % 86_400);
    // Howard Hinnant's civil_from_days for days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if subsec_ticks == 0 {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    } else {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{subsec_ticks:07}Z")
    }
}

/// Typed asset changes with current paths and the previous path of each move.
pub fn asset_changes_json(changes: &ImportedAssetChanges) -> serde_json::Value {
    changes
        .events
        .iter()
        .map(|event| {
            serde_json::json!({
                "kind": event.kind.as_str(),
                "asset": event.asset.to_string(),
                "path": event.path,
                "oldPath": event.old_path,
            })
        })
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum EditorCodeError {
    #[error(transparent)]
    ManagedEditorInvoke(#[from] crate::managed_editor::ManagedEditorInvokeError),

    #[error(transparent)]
    RustEditorCall(#[from] crate::managed_editor::RustEditorCallError),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Joined(#[from] acacia_editor_protocol::JoinedFailuresError),

    #[error("{0}")]
    ExtensionMessage(String),
}

#[derive(Debug, thiserror::Error)]
pub enum BuildPreprocessError {
    #[error("{0}")]
    Processor(String),

    #[error("Build preprocessors could not run: {0}")]
    RunFailed(#[from] EditorCodeError),
}

/// The loaded editor code that hooks run in and events go to.
pub trait EditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), EditorCodeError>;
    fn raise(&self, event: &EditorEvent) -> Result<(), EditorCodeError>;
    /// The commands whose validators say they cannot run now.
    fn disabled_commands(&self) -> Result<Vec<String>, EditorCodeError>;
    /// Run one stage of the build processors; the result lists the ones
    /// that threw.
    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, EditorCodeError>;
    /// Run the asset postprocessors after an import; the result lists the
    /// ones that threw.
    fn run_asset_postprocessors(&self, changes: &ImportedAssetChanges) -> Result<Vec<String>, EditorCodeError>;
}

/// The CoreCLR editor session.
pub struct ManagedEditorCode;

impl EditorCode for ManagedEditorCode {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), EditorCodeError> {
        Ok(crate::managed_editor::run_play_mode_hooks(hook.name())?)
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), EditorCodeError> {
        Ok(crate::managed_editor::raise_editor_event(&event.to_json())?)
    }

    fn disabled_commands(&self) -> Result<Vec<String>, EditorCodeError> {
        Ok(crate::managed_editor::disabled_commands()?)
    }

    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, EditorCodeError> {
        Ok(crate::managed_editor::run_build_processors(&stage.to_json())?)
    }

    fn run_asset_postprocessors(&self, changes: &ImportedAssetChanges) -> Result<Vec<String>, EditorCodeError> {
        Ok(crate::managed_editor::run_asset_postprocessors(
            &asset_changes_json(changes).to_string(),
        )?)
    }
}

/// The part of the session the code was last told about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Observed {
    play_mode: &'static str,
    world: String,
    hierarchy: Vec<HierarchyNode>,
    selection: Vec<String>,
    history: (Option<EditorTransactionId>, Option<EditorTransactionId>),
    console_next_sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HierarchyNode {
    id: String,
    name: String,
    parent: Option<String>,
    order: i32,
    active: bool,
}

impl Observed {
    fn of(session: &EditorSession) -> Self {
        Self {
            play_mode: session.play_session_state().editor_mode_name(),
            world: session.world_document_path().unwrap_or_default().to_owned(),
            hierarchy: session.with_hierarchy_nodes(|nodes| {
                nodes
                    .iter()
                    .map(|node| HierarchyNode {
                        id: node.id.clone(),
                        name: node.name.clone(),
                        parent: node.parent_id.clone(),
                        order: node.order,
                        active: node.active,
                    })
                    .collect()
            }),
            selection: session.selected_node_ids().to_vec(),
            history: session.undo_history_head(),
            console_next_sequence: session.console_next_sequence(),
        }
    }

    fn changes(&self, next: &Self, session: &EditorSession) -> Vec<EditorEvent> {
        let mut events = Vec::new();
        if self.play_mode != next.play_mode {
            events.push(EditorEvent::PlayModeChanged(next.play_mode));
        }
        if self.world != next.world {
            events.push(EditorEvent::WorldChanged(next.world.clone()));
        }
        if self.world != next.world || self.hierarchy != next.hierarchy {
            events.push(EditorEvent::HierarchyChanged);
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
        if next.console_next_sequence != self.console_next_sequence {
            let from_sequence = if next.console_next_sequence < self.console_next_sequence {
                1
            } else {
                self.console_next_sequence
            };
            for (id, entry) in session.console_entries_from(from_sequence) {
                events.push(EditorEvent::ConsoleEntryReceived {
                    id,
                    entry: Box::new(entry),
                });
            }
        }
        events
    }
}

/// Connects the editor to the editor code that is loaded. With none
/// connected, hooks and events go nowhere and nothing is observed.
#[derive(Default)]
pub struct EditorEvents {
    connected: RefCell<Option<(Rc<dyn EditorCode>, Observed)>>,
    disabled: RefCell<BTreeSet<String>>,
    menu_stale: Cell<bool>,
    /// Events the editor raised rather than observed, in order.
    pending: RefCell<Vec<EditorEvent>>,
    building: Cell<bool>,
}

impl EditorEvents {
    /// Hooks and events go to `code` from now on; it hears about changes
    /// made after this point. Its menu state is read on the next delivery.
    pub fn connect(&self, code: Rc<dyn EditorCode>, session: &EditorSession) {
        *self.connected.borrow_mut() = Some((code, Observed::of(session)));
        self.disabled.borrow_mut().clear();
        self.pending.borrow_mut().clear();
        self.menu_stale.set(true);
    }

    pub fn disconnect(&self) {
        self.connected.borrow_mut().take();
        self.disabled.borrow_mut().clear();
        self.pending.borrow_mut().clear();
        self.menu_stale.set(false);
    }

    /// Read the menu state again on the next delivery, as after a command
    /// ran: the command may have changed what its validator reads.
    pub fn invalidate_menu_state(&self) {
        self.menu_stale.set(self.connected.borrow().is_some());
    }

    /// Whether no validator disables `command_id`, as of the last delivery.
    pub fn command_enabled(&self, command_id: &str) -> bool {
        !self.disabled.borrow().contains(command_id)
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

    /// Run the build preprocessors before `build` starts. The first one that
    /// throws fails the build, and the error says which and why. They call
    /// back into the editor, so no session borrow may be held.
    pub fn preprocess_build(&self, build: &PlayerBuild) -> Result<(), BuildPreprocessError> {
        let Some(code) = self.code() else {
            return Ok(());
        };
        match code.run_build_processors(&BuildStage::Preprocess(build)) {
            Ok(failures) => failures
                .into_iter()
                .next()
                .map_or(Ok(()), |failure| Err(BuildPreprocessError::Processor(failure))),
            Err(error) => Err(BuildPreprocessError::RunFailed(error)),
        }
    }

    /// Tell the code `build` started, on the next delivery.
    pub fn build_started(&self, build: PlayerBuild) {
        self.building.set(true);
        self.raise_later(EditorEvent::BuildStarted(build));
    }

    pub(crate) fn build_pending(&self) -> bool {
        self.building.get()
            || self
                .pending
                .borrow()
                .iter()
                .any(|event| matches!(event, EditorEvent::BuildFinished(_)))
    }

    /// Run the build postprocessors with how a build ended, then tell the
    /// code it finished on the next delivery. One that throws does not stop
    /// the others; the console says which and why. They call back into the
    /// editor, so no session borrow may be held.
    pub fn postprocess_build(&self, report: PlayerBuildReport, session: &RefCell<EditorSession>) {
        let Some(code) = self.code() else {
            self.building.set(false);
            return;
        };
        let failures = code
            .run_build_processors(&BuildStage::Postprocess(&report))
            .unwrap_or_else(|error| vec![format!("Build postprocessors could not run: {error}")]);
        let mut console = session.borrow_mut();
        for failure in failures {
            console.push_console_entry(ConsoleEntry::error(failure, "build"));
        }
        self.raise_later(EditorEvent::BuildFinished(Box::new(report)));
        self.building.set(false);
    }

    /// Run the asset postprocessors with what an import changed, then tell
    /// the code on the next delivery. One that throws does not stop the
    /// others; the console says which and why. They call back into the
    /// editor, so no session borrow may be held.
    pub fn postprocess_assets(&self, changes: ImportedAssetChanges, session: &RefCell<EditorSession>) {
        if changes.is_empty() {
            return;
        }
        let Some(code) = self.code() else {
            return;
        };
        let failures = code
            .run_asset_postprocessors(&changes)
            .unwrap_or_else(|error| vec![format!("Asset postprocessors could not run: {error}")]);
        let mut console = session.borrow_mut();
        for failure in failures {
            console.push_console_entry(ConsoleEntry::error(failure, "assets"));
        }
        self.raise_later(EditorEvent::AssetsChanged(changes));
    }

    /// Raise the payload-free change a package's route reports, by its wire
    /// kind. `false` for a kind no package raises.
    pub(crate) fn raise_package_event(&self, kind: &str) -> bool {
        let event = match kind {
            "terrain2dPointSelectionChanged" => EditorEvent::Terrain2DPointSelectionChanged,
            "tilemap3dBrushChanged" => EditorEvent::Tilemap3DBrushChanged,
            _ => return false,
        };
        self.raise_later(event);
        true
    }

    fn raise_later(&self, event: EditorEvent) {
        if self.connected.borrow().is_some() {
            self.pending.borrow_mut().push(event);
        }
    }

    /// Tell the code what changed since it last heard, in a fixed order:
    /// play mode, world, hierarchy, selection, undo, console entries, then
    /// build and asset events raised since. Handlers call back into the editor,
    /// so no session borrow may be held. A change a handler makes is told on
    /// the next delivery. Returns whether handlers or validators ran.
    pub fn deliver(&self, session: &RefCell<EditorSession>) -> bool {
        let (code, events) = {
            let mut connected = self.connected.borrow_mut();
            let Some((code, observed)) = connected.as_mut() else {
                return false;
            };
            let session_ref = session.borrow();
            let next = Observed::of(&session_ref);
            let mut events = observed.changes(&next, &session_ref);
            events.append(&mut self.pending.borrow_mut());
            *observed = next;
            (Rc::clone(code), events)
        };
        let menu_stale = self.menu_stale.replace(false) || !events.is_empty();
        for event in events {
            if let Err(error) = code.raise(&event) {
                self.report_delivery_failure(
                    session,
                    format!("Editor events could not reach the editor code: {error}"),
                );
            }
        }
        if menu_stale {
            self.read_menu_state(code.as_ref(), session);
        }
        menu_stale
    }

    // After the handlers ran, so a validator sees what they changed. A
    // failed read keeps the last state; the next change reads it again.
    fn read_menu_state(&self, code: &dyn EditorCode, session: &RefCell<EditorSession>) {
        match code.disabled_commands() {
            Ok(disabled) => *self.disabled.borrow_mut() = disabled.into_iter().collect(),
            Err(error) => {
                self.report_delivery_failure(session, format!("Editor menu validators could not be read: {error}"))
            }
        }
    }

    // Advance the observed console sequence past the host's own delivery
    // failure entry so a broken extension session cannot loop on its own error.
    fn report_delivery_failure(&self, session: &RefCell<EditorSession>, message: String) {
        let mut session = session.borrow_mut();
        session.push_console_entry(ConsoleEntry::error(message, "editor extensions"));
        if let Some((_, observed)) = self.connected.borrow_mut().as_mut() {
            observed.console_next_sequence = session.console_next_sequence();
        }
    }

    fn code(&self) -> Option<Rc<dyn EditorCode>> {
        self.connected.borrow().as_ref().map(|(code, _)| Rc::clone(code))
    }
}

#[cfg(test)]
#[path = "tests/editor_events.rs"]
pub(crate) mod tests;
