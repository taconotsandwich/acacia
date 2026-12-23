use std::sync::{Arc, Mutex};

use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
use acacia_api_manifest::DescriptorManifest;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};
use uuid::Uuid;

use acacia_core::CursorLockMode;

use crate::{
    play::{
        LiveNodeEdit, PlayCursor, PlayError, PlayFailedLoad, PlayLog, PlayModeBackend, PlayProgress, PlayRunMode,
        PlaySessionStart, PlaySessionState, PlayStepResult, PlayViewport, PlayWorldQuery,
    },
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    state::{ConsoleEntry, EditorState, Node, NodeDimension},
};

use super::{EditorSession, InspectorFieldEdit, InspectorNodeAction};

/// The live edits a backend received, as (node name, edited part).
pub(super) type LiveEdits = Arc<Mutex<Vec<(String, LiveNodeEdit)>>>;

#[derive(Debug)]
pub(super) struct LifecycleBackend {
    active: bool,
    world: Option<NodeFile>,
    enter_logs: Vec<PlayLog>,
    live_edits: LiveEdits,
}

impl LifecycleBackend {
    fn with_enter_error_log() -> Self {
        Self {
            active: false,
            world: None,
            enter_logs: vec![PlayLog::error("runtime error")],
            live_edits: LiveEdits::default(),
        }
    }

    pub(super) fn recording(live_edits: &LiveEdits) -> Self {
        Self {
            active: false,
            world: None,
            enter_logs: Vec::new(),
            live_edits: Arc::clone(live_edits),
        }
    }
}

impl PlayModeBackend for LifecycleBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult {
            frame: 0,
            logs: std::mem::take(&mut self.enter_logs),
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if !self.active {
            return Err(PlayError::NotActive);
        }
        Ok(PlayStepResult {
            frame: u64::from(frames),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.live_edits
            .lock()
            .unwrap()
            .push((node.name.to_string(), edit.clone()));
        Ok(())
    }
}

#[test]
fn session_owns_play_lifecycle_and_console_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.push_console_entry(ConsoleEntry::info("remove on play", "test"));
    session.set_console_clear_on_play(true);
    session.set_console_error_pause_enabled(true);
    session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap();

    session.enter_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    let console = session.snapshot().console_entries;
    assert!(!console.iter().any(|entry| entry.message == "remove on play"));
    assert!(console.iter().any(|entry| entry.message == "runtime error"));

    session.resume_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Playing);
    session.pause_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    session.resume_play_mode().unwrap();
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Playing);
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Stopped);
    assert!(!session.play_backend_active());
}

/// The calls a backend received, in order.
type Calls = Arc<Mutex<Vec<String>>>;

/// A backend that runs the game on a loop of its own, as the play child does.
#[derive(Debug, Default)]
struct LoopingBackend {
    active: bool,
    world: Option<NodeFile>,
    calls: Calls,
    /// What the next poll reports.
    next_progress: Arc<Mutex<Option<PlayProgress>>>,
    /// What the game fails to decode in its next step.
    failed_loads: Arc<Mutex<Vec<PlayFailedLoad>>>,
}

impl LoopingBackend {
    fn record(&self, call: impl Into<String>) {
        self.calls.lock().unwrap().push(call.into());
    }
}

impl PlayModeBackend for LoopingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.record("enter");
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult {
            frame: 0,
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.record(format!("step({frames})"));
        Ok(PlayStepResult {
            frame: u64::from(frames),
            failed_loads: std::mem::take(&mut *self.failed_loads.lock().unwrap()),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.record("exit");
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        self.record(format!("set_run_mode({mode:?})"));
        Ok(())
    }

    fn poll(&mut self, _world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        self.record("poll");
        let progress = self.next_progress.lock().unwrap().take().unwrap_or_default();
        if progress.runtime_error.is_some() {
            self.active = false;
        }
        Ok(progress)
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.record("refresh_imports");
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

/// New imports go to a game that runs, and to nothing else; a backend that
/// cannot take them says so.
#[test]
fn new_imports_reach_only_a_running_game() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("imports-project"), None).unwrap();
    let backend = LoopingBackend::default();
    let calls = Arc::clone(&backend.calls);
    session.install_play_backend(backend).unwrap();
    assert!(!session.refresh_play_imports().unwrap());

    session.enter_play_mode().unwrap();
    calls.lock().unwrap().clear();
    assert!(session.refresh_play_imports().unwrap());
    session.exit_play_mode().unwrap();
    assert!(!session.refresh_play_imports().unwrap());
    assert_eq!(*calls.lock().unwrap(), ["refresh_imports", "exit"]);

    session
        .install_play_backend(LifecycleBackend::recording(&LiveEdits::default()))
        .unwrap();
    session.enter_play_mode().unwrap();
    let error = session.refresh_play_imports().unwrap_err();
    assert!(
        matches!(
            &error,
            crate::session::SessionPlayError::RefreshImportsFailed(source)
                if matches!(
                    source.as_ref(),
                    PlayError::Backend(message) if message.contains("does not refresh imported assets")
                )
        ),
        "{error}"
    );
}

/// What the game failed to decode comes back on its polls and its steps as
/// loads the import service can import again; one that names no object is
/// dropped.
#[test]
fn a_load_the_editor_reports_is_handed_over_once() {
    let mut session = EditorSession::new();
    let reported = acacia_asset::FailedLoad {
        asset_id: acacia_core::AssetId::from_stable_name("assets/ui/hud.html"),
        object_sha256: acacia_asset::hash_bytes(b"written by an older engine"),
        message: "UI document 'assets/ui/hud.html' does not decode".to_owned(),
    };

    session.editor_state().report_failed_load(reported.clone());

    assert_eq!(session.take_failed_loads(), [reported]);
    assert!(session.take_failed_loads().is_empty(), "a load is handed over once");
}

/// A backend whose world holds an imported instance that does not decode.
#[derive(Debug)]
struct UndecodableWorld(PlayFailedLoad);

impl PlayModeBackend for UndecodableWorld {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::Undecodable {
            message: "node instance expansion failed: the packed node does not decode".to_owned(),
            load: self.0.clone(),
        })
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

#[test]
fn an_instance_play_cannot_decode_is_handed_over_with_the_refusal() {
    let mut session = lamp_session();
    let load = PlayFailedLoad {
        asset_id: acacia_core::AssetId::from_stable_name("assets/props/lamp.glb#node.acacia"),
        object_sha256: "ef".repeat(32),
        message: "the packed node does not decode".to_owned(),
    };
    session.install_play_backend(UndecodableWorld(load.clone())).unwrap();

    let refusal = session.enter_play_mode().unwrap_err();

    assert!(matches!(refusal, PlayError::Undecodable { .. }), "{refusal:?}");
    let taken = session.take_failed_loads();
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert_eq!(
        (taken[0].asset_id, taken[0].object_sha256.to_string()),
        (load.asset_id, load.object_sha256)
    );
    assert!(session.take_failed_loads().is_empty(), "a load is handed over once");
}

#[test]
fn a_running_game_hands_over_the_loads_it_failed_to_decode() {
    let mut session = lamp_session();
    let backend = LoopingBackend::default();
    let next_progress = Arc::clone(&backend.next_progress);
    let failed_loads = Arc::clone(&backend.failed_loads);
    session.install_play_backend(backend).unwrap();
    session.enter_play_mode().unwrap();
    let load = |name: &str, object_sha256: String| PlayFailedLoad {
        asset_id: acacia_core::AssetId::from_stable_name(name),
        object_sha256,
        message: "deserialization error: bad header".to_owned(),
    };
    *next_progress.lock().unwrap() = Some(PlayProgress {
        failed_loads: vec![
            load("assets/ui/hud.html", "ab".repeat(32)),
            load("assets/ui/hud.html", "no digest".to_owned()),
        ],
        ..PlayProgress::default()
    });
    assert!(
        session.take_failed_loads().is_empty(),
        "nothing is taken before the game runs"
    );

    session.step_play_mode(1).unwrap();
    let polled = session.take_failed_loads();
    session.pause_play_mode().unwrap();
    failed_loads
        .lock()
        .unwrap()
        .push(load("assets/ui/menu.html", "cd".repeat(32)));
    session.step_play_mode(1).unwrap();
    let stepped = session.take_failed_loads();

    let named = |taken: &[acacia_asset::FailedLoad]| -> Vec<(acacia_core::AssetId, String)> {
        taken
            .iter()
            .map(|failed| (failed.asset_id, failed.object_sha256.to_string()))
            .collect()
    };
    assert_eq!(
        named(&polled),
        [(
            acacia_core::AssetId::from_stable_name("assets/ui/hud.html"),
            "ab".repeat(32)
        )],
        "a poll hands its failed loads over, and one that names no object is dropped"
    );
    assert_eq!(polled[0].message, "deserialization error: bad header");
    assert_eq!(
        named(&stepped),
        [(
            acacia_core::AssetId::from_stable_name("assets/ui/menu.html"),
            "cd".repeat(32)
        )],
        "a paused step hands its failed loads over"
    );
    assert!(session.take_failed_loads().is_empty(), "a load is taken once");
}

/// A backend that ticks the game itself is started while Play runs and
/// stopped while it is paused, and the session collects what it did rather
/// than stepping it.
#[test]
fn play_runs_on_the_backend_loop_and_polls_it_instead_of_stepping() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("loop-project"), None).unwrap();
    let backend = LoopingBackend::default();
    let calls = Arc::clone(&backend.calls);
    let next_progress = Arc::clone(&backend.next_progress);
    session.install_play_backend(backend).unwrap();
    let take_calls = || std::mem::take(&mut *calls.lock().unwrap());

    session.enter_play_mode().unwrap();
    assert_eq!(take_calls(), ["enter", "set_run_mode(Paused)"]);

    session.step_play_mode(1).unwrap();
    session.step_play_mode(1).unwrap();
    assert_eq!(
        take_calls(),
        ["set_run_mode(Running)", "poll", "poll"],
        "a running loop is polled, never stepped"
    );

    session.pause_play_mode().unwrap();
    session.step_play_mode(2).unwrap();
    assert_eq!(take_calls(), ["set_run_mode(Paused)", "step(2)"]);
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);

    session.resume_play_mode().unwrap();
    assert_eq!(take_calls(), ["set_run_mode(Running)"]);

    *next_progress.lock().unwrap() = Some(PlayProgress {
        frame: 7,
        logs: vec![PlayLog::info("before the panic")],
        runtime_error: Some("script panic on frame 8: boom".to_string()),
        ..PlayProgress::default()
    });
    let error = session.step_play_mode(1).unwrap_err();
    assert!(
        matches!(
            &error,
            crate::session::SessionPlayError::StepFailed(source)
                if matches!(
                    source.as_ref(),
                    PlayError::Backend(message) if message.contains("script panic on frame 8: boom")
                )
        ),
        "{error}"
    );
    assert_eq!(session.play_session_state(), PlaySessionState::Failed);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "before the panic"),
        "the logs of the frames before the panic still reach the console"
    );
    assert_eq!(take_calls(), ["poll"]);
}

/// The session reports the frame the game last said it reached, whether its
/// own loop ran it there or a step did.
#[test]
fn play_status_reports_the_frame_the_game_reached() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("frame-project"), None).unwrap();
    let backend = LoopingBackend::default();
    let next_progress = Arc::clone(&backend.next_progress);
    session.install_play_backend(backend).unwrap();

    session.enter_play_mode().unwrap();
    assert_eq!(session.play_status().frame, 0, "Play enters on frame 0");
    *next_progress.lock().unwrap() = Some(PlayProgress {
        frame: 5,
        ..PlayProgress::default()
    });
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_status().frame, 5, "the frame the loop reached");
    session.pause_play_mode().unwrap();
    // This backend answers a step with the frames it was asked for.
    session.step_play_mode(2).unwrap();
    assert_eq!(session.play_status().frame, 2, "the frame a step reached");
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_status().frame, 0, "no session, no frame");
}

/// The cursor the game asks for reaches the session with what its own loop
/// reports, and the shell reads it from the snapshot while a game runs.
#[test]
fn play_keeps_the_cursor_the_game_last_asked_for() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("cursor-project"), None).unwrap();
    let backend = LoopingBackend::default();
    let next_progress = Arc::clone(&backend.next_progress);
    session.install_play_backend(backend).unwrap();
    assert_eq!(session.play_cursor(), None, "no game asks for a cursor");

    session.enter_play_mode().unwrap();
    assert_eq!(
        session.play_cursor(),
        Some(PlayCursor::default()),
        "a game that asked for nothing has the free cursor"
    );
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    *next_progress.lock().unwrap() = Some(PlayProgress {
        cursor: Some(locked),
        ..PlayProgress::default()
    });
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_cursor(), Some(locked));
    session.step_play_mode(1).unwrap();
    assert_eq!(
        session.play_cursor(),
        Some(locked),
        "a poll that reports no change keeps the cursor"
    );
    assert_eq!(session.snapshot().play_cursor, Some(locked));
    session.pause_play_mode().unwrap();
    assert_eq!(session.play_cursor(), None, "a paused game gives the cursor back");
    session.resume_play_mode().unwrap();
    assert_eq!(session.play_cursor(), Some(locked), "and has it on resume");

    session.exit_play_mode().unwrap();
    assert_eq!(session.play_cursor(), None, "a game that ended asks for none");
    session.enter_play_mode().unwrap();
    assert_eq!(
        session.play_cursor(),
        Some(PlayCursor::default()),
        "a new session starts from the free cursor"
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn installing_a_backend_cannot_replace_the_running_backend() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap();
    session.enter_play_mode().unwrap();

    let error = session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap_err();

    assert!(
        matches!(error, crate::session::SessionPlayError::CannotReplaceActiveBackend),
        "{error}"
    );
    assert!(session.play_backend_active());
    assert!(session.play_session_state().is_active());
    session.exit_play_mode().unwrap();
}

#[test]
fn settings_edits_report_next_play_only_when_changed_during_active_play() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("settings-project"), None).unwrap();
    session.set_settings_categories(super::player_settings_categories());
    let notices = |session: &EditorSession| {
        session
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message == "Settings change applies on next play.")
            .count()
    };
    assert!(session.set_project_setting("player/default_width", "1280").is_success());
    assert_eq!(notices(&session), 0);
    session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap();
    session.enter_play_mode().unwrap();
    assert!(session.set_project_setting("player/default_width", "1600").is_success());
    assert_eq!(notices(&session), 1);
    session.set_project_setting("player/default_width", "1600");
    session.set_project_setting("player/default_width", "invalid");
    assert_eq!(notices(&session), 1);
    session.pause_play_mode().unwrap();
    assert!(session.set_project_setting("player/default_width", "1920").is_success());
    assert_eq!(notices(&session), 2);
    session.exit_play_mode().unwrap();
    assert!(session.set_project_setting("player/default_width", "2560").is_success());
    assert_eq!(notices(&session), 2);
}

/// A world with one 3D node, Lamp, that carries an enableable Light.
pub(super) fn lamp_session() -> EditorSession {
    EditorSession::from_state(lamp_state())
}

/// The authored state of [`lamp_session`], Lamp selected.
pub(super) fn lamp_state() -> EditorState {
    let mut light = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Light").unwrap(),
        "Light",
        "Light",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    light
        .fields
        .push(acacia_api_desc::field_descriptor!("weight", "Weight", FieldType::F32));
    light.enableable = true;
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(light);

    let mut state = EditorState::default();
    state.set_project("Play", "/tmp/play-live-edits", "Loaded");
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::new_v4(),
            name: "main".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
    );
    state.set_component_manifest(manifest);
    let id = Uuid::new_v4().to_string();
    let mut lamp = Node::new_with_dimension(&id, "Lamp", NodeDimension::D3);
    lamp.components
        .insert("Light".into(), acacia_binary::Value::Table(acacia_binary::Table::new()));
    state.set_nodes(vec![lamp]);
    state.select_node(&id);
    state
}

pub(super) fn inspector(session: &EditorSession) -> InspectorPanel {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

fn field_stamp(session: &EditorSession, component: &str, field: &str) -> String {
    inspector(session)
        .rows
        .into_iter()
        .find(|row| row.component == component && row.field_key == field)
        .unwrap_or_else(|| panic!("no {component}.{field} row"))
        .stamp
}

/// Edit-during-play hands the game only the part of the node an Inspector
/// edit changed, so every other part keeps the state play gave it.
#[test]
fn inspector_edits_during_play_name_the_part_of_the_node_they_change() {
    let live_edits = LiveEdits::default();
    let mut session = lamp_session();
    session
        .install_play_backend(LifecycleBackend::recording(&live_edits))
        .unwrap();
    session.enter_play_mode().unwrap();

    let weight = field_stamp(&session, "Light", "weight");
    assert!(
        session
            .edit_inspector_field(&weight, InspectorFieldEdit::Value("0.5"))
            .is_success()
    );
    let position = field_stamp(&session, "", "position");
    assert!(
        session
            .edit_inspector_field(&position, InspectorFieldEdit::Value("1, 2, 3"))
            .is_success()
    );
    let target = inspector(&session).target.stamp;
    assert!(
        session
            .act_on_inspector_node(&target, InspectorNodeAction::SetActive(false))
            .is_success()
    );

    let lamp = |edit| ("Lamp".to_string(), edit);
    assert_eq!(
        *live_edits.lock().unwrap(),
        [
            lamp(LiveNodeEdit::ComponentFields("Light".to_string())),
            lamp(LiveNodeEdit::Transform),
            lamp(LiveNodeEdit::Active),
        ]
    );
    session.exit_play_mode().unwrap();
}

/// Turning an Inspector section on or off during play reaches the game as
/// that component's enable bit alone.
#[test]
fn section_enable_edits_during_play_reach_the_running_game() {
    let live_edits = LiveEdits::default();
    let mut session = lamp_session();
    session
        .install_play_backend(LifecycleBackend::recording(&live_edits))
        .unwrap();
    session.enter_play_mode().unwrap();

    let target = inspector(&session).target.stamp;
    assert!(
        session
            .act_on_inspector_node(
                &target,
                InspectorNodeAction::SetSectionEnabled {
                    section: "Light",
                    enabled: false,
                },
            )
            .is_success()
    );

    assert_eq!(
        *live_edits.lock().unwrap(),
        [("Lamp".to_string(), LiveNodeEdit::ComponentEnabled("Light".to_string()))]
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn set_section_enabled_resolves_component_key_for_non_script_section() {
    let mut session = lamp_session();
    let target = inspector(&session).target.stamp;
    let result = session.act_on_inspector_node(
        &target,
        InspectorNodeAction::SetSectionEnabled {
            section: "acacia.test.Light",
            enabled: false,
        },
    );
    assert!(result.is_success(), "{}", result.message);
    let section = session
        .snapshot()
        .inspector_sections
        .into_iter()
        .find(|section| section.component == "Light")
        .unwrap();
    assert!(!section.enabled);
}
