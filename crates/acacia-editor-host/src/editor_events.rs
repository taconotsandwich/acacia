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
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_editor::EditorTransactionId;
use acacia_editor::host::profiler_routes;
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::EditorHostValue;
use acacia_editor_protocol::events::EditorEventKind;
use acacia_profiler::{ProfilerFrame, ProfilerSnapshot, ProfilerTarget};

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
    /// The open world document changed, reloaded, reverted, was renamed via
    /// Save As, or closed. Paths match `WorldDocument.Path` or `None` when no
    /// world is open.
    WorldChanged {
        previous_path: Option<String>,
        current_path: Option<String>,
    },
    /// A structural edit, activation, rename, reorder or world replacement
    /// changed the node hierarchy.
    HierarchyChanged {
        added: Vec<String>,
        removed: Vec<String>,
        modified: Vec<String>,
    },
    /// The world-node selection changed.
    SelectionChanged {
        previous: Vec<String>,
        current: Vec<String>,
    },
    /// A change was recorded, undone, redone or cleared; values reflect the
    /// observed undo state when the change occurred.
    UndoChanged {
        can_undo: bool,
        can_redo: bool,
        next_undo_label: Option<String>,
        next_redo_label: Option<String>,
    },
    /// The active terrain tool changed its point selection.
    Terrain2DPointSelectionChanged,
    /// The shared tilemap brush changed.
    TilemapBrushChanged,
    /// A player build passed its build preprocessors.
    BuildStarted(PlayerBuild),
    /// A player build ended, and its build postprocessors ran.
    BuildFinished(Box<PlayerBuildReport>),
    /// An import changed assets, and the asset postprocessors ran.
    AssetsChanged(ImportedAssetChanges),
    /// A console entry was pushed to the session.
    ConsoleEntryReceived { id: u64, entry: Box<ConsoleEntry> },
    /// A completed profiler frame was recorded for the active target.
    ProfilerFrameReceived(Box<ProfilerFrame>),
}

impl EditorEvent {
    pub fn event_kind(&self) -> EditorEventKind {
        match self {
            Self::PlayModeChanged(_) => EditorEventKind::PlayModeChanged,
            Self::WorldChanged { .. } => EditorEventKind::WorldChanged,
            Self::HierarchyChanged { .. } => EditorEventKind::HierarchyChanged,
            Self::SelectionChanged { .. } => EditorEventKind::SelectionChanged,
            Self::UndoChanged { .. } => EditorEventKind::UndoChanged,
            Self::Terrain2DPointSelectionChanged => EditorEventKind::Terrain2DPointSelectionChanged,
            Self::TilemapBrushChanged => EditorEventKind::TilemapBrushChanged,
            Self::BuildStarted(_) => EditorEventKind::BuildStarted,
            Self::BuildFinished(_) => EditorEventKind::BuildFinished,
            Self::AssetsChanged(_) => EditorEventKind::AssetsChanged,
            Self::ConsoleEntryReceived { .. } => EditorEventKind::ConsoleEntryReceived,
            Self::ProfilerFrameReceived(_) => EditorEventKind::ProfilerFrameReceived,
        }
    }

    pub fn kind(&self) -> &'static str {
        self.event_kind().as_str()
    }

    /// Whether this event reflects an authoring/session state change that
    /// invalidates menu validators and refreshes managed surfaces. High-rate
    /// diagnostic streams (`ConsoleEntryReceived`, `ProfilerFrameReceived`)
    /// do not trigger whole-editor refreshes on their own.
    pub fn affects_menus_and_windows(&self) -> bool {
        !matches!(self, Self::ConsoleEntryReceived { .. } | Self::ProfilerFrameReceived(_))
    }

    pub fn to_json(&self) -> String {
        let kind = self.kind();
        match self {
            Self::PlayModeChanged(state) => {
                serde_json::json!({ "kind": kind, "state": state })
            }
            Self::WorldChanged {
                previous_path,
                current_path,
            } => serde_json::json!({
                "kind": kind,
                "previousPath": previous_path,
                "currentPath": current_path,
            }),
            Self::HierarchyChanged {
                added,
                removed,
                modified,
            } => serde_json::json!({
                "kind": kind,
                "added": added,
                "removed": removed,
                "modified": modified,
            }),
            Self::UndoChanged {
                can_undo,
                can_redo,
                next_undo_label,
                next_redo_label,
            } => serde_json::json!({
                "kind": kind,
                "canUndo": can_undo,
                "canRedo": can_redo,
                "nextUndoLabel": next_undo_label,
                "nextRedoLabel": next_redo_label,
            }),
            Self::Terrain2DPointSelectionChanged | Self::TilemapBrushChanged => {
                serde_json::json!({ "kind": kind })
            }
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
            Self::ProfilerFrameReceived(frame) => serde_json::json!({
                "kind": kind,
                "frame": host_value_to_json(profiler_routes::profiler_frame_value(frame)),
            }),
        }
        .to_string()
    }
}

fn host_value_to_json(value: EditorHostValue) -> serde_json::Value {
    match value {
        EditorHostValue::Null => serde_json::Value::Null,
        EditorHostValue::Bool(v) => serde_json::Value::Bool(v),
        EditorHostValue::I64(v) => serde_json::Value::Number(v.into()),
        EditorHostValue::U64(v) => serde_json::Value::Number(v.into()),
        EditorHostValue::F64(v) => serde_json::Number::from_f64(if v.is_finite() { v } else { 0.0 })
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        EditorHostValue::String(v) => serde_json::Value::String(v),
        EditorHostValue::List(values) => serde_json::Value::Array(values.into_iter().map(host_value_to_json).collect()),
        EditorHostValue::Object(fields) => {
            serde_json::Value::Object(fields.into_iter().map(|(k, v)| (k, host_value_to_json(v))).collect())
        }
    }
}

fn console_entry_event_json(id: u64, entry: &ConsoleEntry) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "timestamp": format_utc_rfc3339(entry.timestamp),
        "frame": entry.frame.unwrap_or(0),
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
    /// Whether any handler or open window in this code subscribes to `kind`.
    fn has_subscribers(&self, _kind: EditorEventKind) -> bool {
        true
    }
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

    fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        crate::managed_editor::live_host::managed_event_subscribed(kind)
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
    world: Option<String>,
    world_generation: u64,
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

/// Compare two hierarchy snapshots in O(N) time while keeping output in
/// deterministic hierarchy order (never iterating a hash table for output).
fn diff_hierarchy(
    previous: &[HierarchyNode],
    next: &[HierarchyNode],
    world_replaced: bool,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    if world_replaced {
        let added = next.iter().map(|node| node.id.clone()).collect();
        let removed = previous.iter().map(|node| node.id.clone()).collect();
        return (added, removed, Vec::new());
    }
    let previous_by_id: HashMap<&str, &HierarchyNode> = previous.iter().map(|node| (node.id.as_str(), node)).collect();
    let next_ids: HashSet<&str> = next.iter().map(|node| node.id.as_str()).collect();
    let mut added = Vec::new();
    let mut modified = Vec::new();
    for node in next {
        match previous_by_id.get(node.id.as_str()) {
            None => added.push(node.id.clone()),
            Some(old) if *old != node => modified.push(node.id.clone()),
            Some(_) => {}
        }
    }
    let removed = previous
        .iter()
        .filter(|node| !next_ids.contains(node.id.as_str()))
        .map(|node| node.id.clone())
        .collect();
    (added, removed, modified)
}

impl Observed {
    fn of(session: &EditorSession) -> Self {
        Self {
            play_mode: session.play_session_state().editor_mode_name(),
            world: session.world_document_path().map(str::to_owned),
            world_generation: session.world_document_generation(),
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

    /// Observe changes between `self` and `next`, returning the events to raise
    /// for subscribed kinds and whether any authoring state changed (which
    /// refreshes menus and windows even when no handler listens).
    fn changes(
        &self,
        next: &Self,
        session: &EditorSession,
        code: &dyn EditorCode,
        #[cfg(test)] hierarchy_diffs: &Cell<usize>,
    ) -> (Vec<EditorEvent>, bool) {
        let mut events = Vec::new();
        let mut state_changed = false;
        if self.play_mode != next.play_mode {
            state_changed = true;
            if code.has_subscribers(EditorEventKind::PlayModeChanged) {
                events.push(EditorEvent::PlayModeChanged(next.play_mode));
            }
        }
        let world_replaced = self.world_generation != next.world_generation;
        if world_replaced || self.world != next.world {
            state_changed = true;
            if code.has_subscribers(EditorEventKind::WorldChanged) {
                events.push(EditorEvent::WorldChanged {
                    previous_path: self.world.clone(),
                    current_path: next.world.clone(),
                });
            }
        }
        if world_replaced || self.hierarchy != next.hierarchy {
            state_changed = true;
            if code.has_subscribers(EditorEventKind::HierarchyChanged) {
                #[cfg(test)]
                hierarchy_diffs.set(hierarchy_diffs.get() + 1);
                let (added, removed, modified) = diff_hierarchy(&self.hierarchy, &next.hierarchy, world_replaced);
                events.push(EditorEvent::HierarchyChanged {
                    added,
                    removed,
                    modified,
                });
            }
        }
        if self.selection != next.selection {
            state_changed = true;
            if code.has_subscribers(EditorEventKind::SelectionChanged) {
                events.push(EditorEvent::SelectionChanged {
                    previous: self.selection.clone(),
                    current: next.selection.clone(),
                });
            }
        }
        if self.history != next.history {
            state_changed = true;
            if code.has_subscribers(EditorEventKind::UndoChanged) {
                events.push(EditorEvent::UndoChanged {
                    can_undo: session.can_undo(),
                    can_redo: session.can_redo(),
                    next_undo_label: session.next_undo_label().map(str::to_owned),
                    next_redo_label: session.next_redo_label().map(str::to_owned),
                });
            }
        }
        if code.has_subscribers(EditorEventKind::ConsoleEntryReceived)
            && next.console_next_sequence != self.console_next_sequence
        {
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
        (events, state_changed)
    }
}

#[derive(Default)]
struct InspectedProfilerCursor {
    session: Option<String>,
    last_frame: Option<u64>,
}

#[derive(Default)]
struct ProfilerCursor {
    viewport_last: Option<u64>,
    play: InspectedProfilerCursor,
    remote: InspectedProfilerCursor,
}

impl ProfilerCursor {
    fn inspected_mut(&mut self, target: ProfilerTarget) -> Option<&mut InspectedProfilerCursor> {
        match target {
            ProfilerTarget::EditorViewport => None,
            ProfilerTarget::PlayMode => Some(&mut self.play),
            ProfilerTarget::Remote => Some(&mut self.remote),
        }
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
    profiler: RefCell<ProfilerCursor>,
    profiler_subscribed: Cell<bool>,
    building: Cell<bool>,
    #[cfg(test)]
    hierarchy_diffs: Cell<usize>,
}

impl EditorEvents {
    /// Hooks and events go to `code` from now on; it hears about changes
    /// made after this point. Its menu state is read on the next delivery.
    pub fn connect(&self, code: Rc<dyn EditorCode>, session: &EditorSession) {
        *self.connected.borrow_mut() = Some((code, Observed::of(session)));
        self.disabled.borrow_mut().clear();
        self.pending.borrow_mut().clear();
        *self.profiler.borrow_mut() = ProfilerCursor::default();
        self.profiler_subscribed.set(false);
        self.menu_stale.set(true);
        #[cfg(test)]
        self.hierarchy_diffs.set(0);
    }

    pub fn disconnect(&self) {
        self.connected.borrow_mut().take();
        self.disabled.borrow_mut().clear();
        self.pending.borrow_mut().clear();
        *self.profiler.borrow_mut() = ProfilerCursor::default();
        self.profiler_subscribed.set(false);
        self.menu_stale.set(false);
        #[cfg(test)]
        self.hierarchy_diffs.set(0);
    }

    #[cfg(test)]
    pub(crate) fn hierarchy_diff_count(&self) -> usize {
        self.hierarchy_diffs.get()
    }

    /// Whether editor code is currently connected to receive events.
    pub fn is_connected(&self) -> bool {
        self.connected.borrow().is_some()
    }

    /// Whether any connected editor code currently subscribes to `kind`.
    pub fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        self.connected
            .borrow()
            .as_ref()
            .is_some_and(|(code, _)| code.has_subscribers(kind))
    }

    /// Advance the observed console sequence to `session`'s current tip so
    /// entries logged before a new `ConsoleEntryReceived` subscription are not
    /// replayed as backlog.
    pub fn seed_console_sequence(&self, session: &EditorSession) {
        if let Some((_, observed)) = self.connected.borrow_mut().as_mut() {
            observed.console_next_sequence = session.console_next_sequence();
        }
    }

    /// Whether profiler frame observation cursors have been seeded for the
    /// current `ProfilerFrameReceived` subscription span.
    pub fn profiler_subscription_active(&self) -> bool {
        self.profiler_subscribed.get()
    }

    /// Stop observing profiler frames and discard any queued profiler events.
    pub fn clear_profiler_subscription(&self) {
        if self.profiler_subscribed.replace(false) {
            *self.profiler.borrow_mut() = ProfilerCursor::default();
        }
        self.pending
            .borrow_mut()
            .retain(|event| !matches!(event, EditorEvent::ProfilerFrameReceived(_)));
    }

    /// Record the viewport's latest profiler frame on connect or subscription
    /// so pre-existing buffered frames are not replayed as newly captured events.
    pub fn seed_profiler_viewport(&self, latest: Option<u64>) {
        if self.has_subscribers(EditorEventKind::ProfilerFrameReceived) {
            self.profiler.borrow_mut().viewport_last = latest;
            self.profiler_subscribed.set(true);
        } else {
            self.clear_profiler_subscription();
        }
    }

    /// Seed the cursor for an inspected `PlayMode` or `Remote` target when
    /// `ProfilerFrameReceived` gains a subscriber so buffered frames are not
    /// replayed as backlog.
    pub fn seed_profiler_inspected(&self, session: &RefCell<EditorSession>, target: ProfilerTarget) {
        if !self.has_subscribers(EditorEventKind::ProfilerFrameReceived) || target == ProfilerTarget::EditorViewport {
            return;
        }
        let Ok(session_key) = session
            .try_borrow()
            .map(|session| session.profiler_inspection_session_key(target))
        else {
            return;
        };
        let Some(session_key) = session_key else {
            if let Some(slot) = self.profiler.borrow_mut().inspected_mut(target) {
                slot.session = None;
                slot.last_frame = None;
            }
            self.profiler_subscribed.set(true);
            return;
        };
        let newest = session
            .try_borrow_mut()
            .ok()
            .and_then(|mut session| session.inspect_profiler_snapshot(target, None, 1).ok())
            .and_then(|(_, snapshot)| snapshot.summaries.last().map(|summary| summary.frame_number));
        if let Some(slot) = self.profiler.borrow_mut().inspected_mut(target) {
            slot.session = Some(session_key);
            slot.last_frame = newest;
        }
        self.profiler_subscribed.set(true);
    }

    /// Queue `ProfilerFrameReceived` for any new viewport frames since the
    /// last observation.
    pub fn observe_viewport_profiler(&self, render: &crate::render_coordinator::RenderCoordinator) {
        if !self.has_subscribers(EditorEventKind::ProfilerFrameReceived) {
            self.clear_profiler_subscription();
            return;
        }
        let last_seen = self.profiler.borrow().viewport_last;
        let (next_cursor, frames) = render.profiler_frames_after(last_seen);
        self.profiler.borrow_mut().viewport_last = next_cursor;
        for frame in frames {
            self.raise_later(EditorEvent::ProfilerFrameReceived(Box::new(frame)));
        }
    }

    /// Queue `ProfilerFrameReceived` for any new frames from an inspected
    /// `PlayMode` or `Remote` target, reusing `panel_snapshot` when the
    /// Profiler panel already polled that target on this tick.
    pub fn observe_inspected_profiler(
        &self,
        session: &RefCell<EditorSession>,
        target: ProfilerTarget,
        panel_snapshot: Option<&ProfilerSnapshot>,
    ) {
        if !self.has_subscribers(EditorEventKind::ProfilerFrameReceived) || target == ProfilerTarget::EditorViewport {
            if !self.has_subscribers(EditorEventKind::ProfilerFrameReceived) {
                self.clear_profiler_subscription();
            }
            return;
        }
        let session_key = session.borrow().profiler_inspection_session_key(target);
        let Some(session_key) = session_key else {
            if let Some(slot) = self.profiler.borrow_mut().inspected_mut(target) {
                slot.session = None;
                slot.last_frame = None;
            }
            return;
        };
        let last_seen = {
            let mut cursor = self.profiler.borrow_mut();
            let Some(slot) = cursor.inspected_mut(target) else {
                return;
            };
            if slot.session.as_deref() != Some(session_key.as_str()) {
                slot.session = Some(session_key.clone());
                slot.last_frame = None;
            }
            slot.last_frame
        };
        let owned_snapshot;
        let snapshot = match panel_snapshot {
            Some(snapshot) => snapshot,
            None => {
                let Ok((_, snapshot)) = session.borrow_mut().inspect_profiler_snapshot(target, None, 2) else {
                    return;
                };
                owned_snapshot = snapshot;
                &owned_snapshot
            }
        };
        let Some(newest) = snapshot.summaries.last().map(|summary| summary.frame_number) else {
            let mut cursor = self.profiler.borrow_mut();
            if let Some(slot) = cursor.inspected_mut(target)
                && slot.session.as_deref() == Some(session_key.as_str())
            {
                slot.last_frame = None;
            }
            return;
        };
        if last_seen == Some(newest) {
            return;
        }
        let prev_summary = snapshot
            .summaries
            .len()
            .checked_sub(2)
            .map(|index| snapshot.summaries[index].frame_number);
        let single_unseen = match (last_seen, prev_summary) {
            (_, None) => true,
            (Some(last), Some(prev)) if newest > last && last >= prev => true,
            _ => false,
        };
        let frames = if single_unseen {
            if snapshot
                .selected_frame
                .as_ref()
                .is_some_and(|frame| frame.frame_number == newest)
            {
                snapshot.selected_frame.clone().into_iter().collect()
            } else {
                match session.borrow_mut().inspect_profiler_frame(target, newest) {
                    Ok(frame) => frame.into_iter().collect(),
                    Err(_) => return,
                }
            }
        } else {
            let start_frame = match last_seen {
                Some(last) if newest > last => last.saturating_add(1),
                _ => 0,
            };
            match session
                .borrow_mut()
                .inspect_profiler_frames(target, start_frame, newest)
            {
                Ok(frames) => frames,
                Err(_) => return,
            }
        };
        if let Some(last) = frames.last().map(|frame| frame.frame_number) {
            let mut cursor = self.profiler.borrow_mut();
            if let Some(slot) = cursor.inspected_mut(target)
                && slot.session.as_deref() == Some(session_key.as_str())
            {
                slot.last_frame = Some(last);
            }
        }
        for frame in frames {
            self.raise_later(EditorEvent::ProfilerFrameReceived(Box::new(frame)));
        }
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
            "tilemapBrushChanged" => EditorEvent::TilemapBrushChanged,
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
    /// build, asset, package and profiler events raised since. Handlers call
    /// back into the editor, so no session borrow may be held. A change a
    /// handler makes is told on the next delivery. Returns whether authoring
    /// state or menu validity changed and managed surfaces should refresh.
    pub fn deliver(&self, session: &RefCell<EditorSession>) -> bool {
        let (code, events, state_changed) = {
            let mut connected = self.connected.borrow_mut();
            let Some((code, observed)) = connected.as_mut() else {
                return false;
            };
            let session_ref = session.borrow();
            let next = Observed::of(&session_ref);
            let (mut events, mut state_changed) = observed.changes(
                &next,
                &session_ref,
                code.as_ref(),
                #[cfg(test)]
                &self.hierarchy_diffs,
            );
            let pending = std::mem::take(&mut *self.pending.borrow_mut());
            state_changed |= pending.iter().any(EditorEvent::affects_menus_and_windows);
            events.extend(pending);
            *observed = next;
            (Rc::clone(code), events, state_changed)
        };
        let menu_stale = self.menu_stale.replace(false) || state_changed;
        for event in events {
            if !code.has_subscribers(event.event_kind()) {
                continue;
            }
            let _suppress = matches!(event, EditorEvent::ConsoleEntryReceived { .. })
                .then(|| ConsoleEventSuppressionGuard::enter(session));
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

    // Suppress the host's own delivery failure entry from `ConsoleEntryReceived`
    // while keeping it visible in Console, without swallowing unrelated entries
    // pushed by other code in the same tick.
    fn report_delivery_failure(&self, session: &RefCell<EditorSession>, message: String) {
        let mut session = session.borrow_mut();
        session.begin_console_event_suppression();
        session.push_console_entry(ConsoleEntry::error(message, "editor extensions"));
        session.end_console_event_suppression();
        session.publish_snapshot();
    }

    fn code(&self) -> Option<Rc<dyn EditorCode>> {
        self.connected.borrow().as_ref().map(|(code, _)| Rc::clone(code))
    }
}

struct ConsoleEventSuppressionGuard<'a> {
    session: &'a RefCell<EditorSession>,
    _log_scope: acacia_console::SuppressedLogScope,
}

impl<'a> ConsoleEventSuppressionGuard<'a> {
    fn enter(session: &'a RefCell<EditorSession>) -> Self {
        session.borrow_mut().begin_console_event_suppression();
        Self {
            session,
            _log_scope: acacia_console::SuppressedLogScope::enter(),
        }
    }
}

impl Drop for ConsoleEventSuppressionGuard<'_> {
    fn drop(&mut self) {
        self.session.borrow_mut().end_console_event_suppression();
    }
}

#[cfg(test)]
#[path = "tests/editor_events.rs"]
pub(crate) mod tests;
