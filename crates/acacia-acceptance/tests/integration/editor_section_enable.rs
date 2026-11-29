//! The Inspector's section toggle during Play reaches each 2D runtime
//! component by its canonical UUID. Each component comes with its own package,
//! so each test selects the one package it exercises.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_binary::{Table, Value};
use acacia_editor::{
    play::{
        LiveNodeEdit, PlayError, PlayModeBackend, PlayStepResult, PlayViewport, PlayWorldDiff,
        PlayWorldQuery, PlayWorldTracker, PlayWorldView,
    },
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    session::{EditorSession, InspectorNodeAction},
    state::{EditorState, Node, NodeDimension},
};
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};
use uuid::Uuid;

/// The running game's world, which a test changes the way the game would.
#[derive(Debug, Default)]
struct Game {
    nodes: Vec<NodeData>,
    /// The live edits the editor sent, with the node it sent each with.
    applied: Vec<(NodeData, LiveNodeEdit)>,
}

type SharedGame = Arc<Mutex<Game>>;

#[derive(Debug)]
struct RunningGame {
    game: SharedGame,
    sent: PlayWorldTracker,
    active: bool,
}

impl RunningGame {
    fn new(game: &SharedGame) -> Self {
        Self {
            game: Arc::clone(game),
            sent: PlayWorldTracker::default(),
            active: false,
        }
    }
}

impl PlayModeBackend for RunningGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.sent = PlayWorldTracker::default();
        self.game.lock().unwrap().nodes = world.nodes.clone();
        Ok(PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::backend("the editor reads the world as diffs"))
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let game = self.game.lock().unwrap();
        Ok(self.sent.diff(query, game.nodes.clone(), None))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        let mut game = self.game.lock().unwrap();
        game.applied.push((node.clone(), edit.clone()));
        if let Some(held) = game.nodes.iter_mut().find(|held| held.id == node.id) {
            *held = node.clone();
        }
        Ok(())
    }
}

/// A loaded project with a world document open, as Play enters it.
fn project_state() -> EditorState {
    let mut state = EditorState::default();
    state.set_project("Play", "/tmp/play-live-edits", "Loaded");
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::new_v4(),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
    );
    state
}

/// `session` in Play, its game shared with the test.
fn playing_with(mut session: EditorSession) -> (EditorSession, SharedGame) {
    let game = SharedGame::default();
    session
        .install_play_backend(RunningGame::new(&game))
        .unwrap();
    session.enter_play_mode().unwrap();
    (session, game)
}

fn inspector(session: &EditorSession) -> InspectorPanel {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

/// The live edits the game got since the last call, by the node each sent.
fn sent(game: &SharedGame) -> Vec<(Uuid, LiveNodeEdit)> {
    std::mem::take(&mut game.lock().unwrap().applied)
        .into_iter()
        .map(|(node, edit)| (node.id, edit))
        .collect()
}

/// The game's node `id`.
fn game_node(game: &SharedGame, id: Uuid) -> NodeData {
    let game = game.lock().unwrap();
    game.nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .clone()
}

fn assert_section_enable_reaches(name: &str, uuid: &str) {
    crate::initialize_editor_registry();
    let mut state = project_state();
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    let descriptor = manifest
        .components
        .iter()
        .find(|entry| entry.name == name)
        .unwrap()
        .clone();
    assert_eq!(descriptor.id.to_string(), uuid);
    state.set_component_manifest(manifest);
    let mut node =
        Node::new_with_dimension(Uuid::new_v4().to_string(), "Camera", NodeDimension::D2);
    let id: Uuid = node.id.parse().unwrap();
    node.components
        .insert(name.into(), Value::Table(Table::new()));
    state.set_nodes(vec![node]);
    let (mut session, game) = playing_with(EditorSession::from_state(state));
    session.select_node(&id.to_string());
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(id),
        ui_canvases: false,
    }));

    for enabled in [false, true] {
        // Runtime snapshots use canonical UUID keys and encoded field IDs.
        let mut runtime = game.lock().unwrap();
        let fields = runtime.nodes[0].components.remove(name).unwrap();
        runtime.nodes[0].components.insert(
            uuid.into(),
            acacia_node::file::encode_component_payload(&descriptor, fields).unwrap(),
        );
        drop(runtime);
        session.step_play_mode(1).unwrap();
        let panel = inspector(&session);
        let section = panel
            .rows
            .iter()
            .find(|row| row.editor_kind == "section-header" && row.field_key == uuid)
            .expect("the running Inspector header must supply the canonical UUID");
        let result = session.act_on_inspector_node(
            &panel.target.stamp,
            InspectorNodeAction::SetSectionEnabled {
                section: &section.field_key,
                enabled,
            },
        );
        assert!(result.is_success(), "{name}: {result:?}");
        let applied = game_node(&game, id);
        assert_eq!(
            acacia_node::component_table_enabled(applied.components[name].as_table().unwrap()),
            enabled
        );
        assert_eq!(applied.components.len(), 1);
    }
    assert_eq!(
        sent(&game),
        vec![(id, LiveNodeEdit::ComponentEnabled(name.into())); 2]
    );
    session.exit_play_mode().unwrap();
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn inspector_uuid_section_enable_during_play_reaches_camera2d() {
    assert_section_enable_reaches("Camera2D", "72b0ca4f-439c-5763-a2e7-dcb40904e3d6");
}

#[cfg(feature = "acacia-physics2d")]
#[test]
fn inspector_uuid_section_enable_during_play_reaches_collider2d() {
    assert_section_enable_reaches("Collider2D", "19686a11-69fc-5558-a140-5814e7c5f8a4");
}

#[cfg(feature = "acacia-audio")]
#[test]
fn inspector_uuid_section_enable_during_play_reaches_audio_source2d() {
    assert_section_enable_reaches("AudioSource2D", "882b0ac4-1d46-5e74-8786-6ba6f13abe46");
}
