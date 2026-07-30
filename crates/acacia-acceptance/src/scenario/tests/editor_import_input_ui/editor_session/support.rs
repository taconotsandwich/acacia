use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_editor::{
    session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession},
    state::{EditorPanelSnapshot, Node, NodeDimension},
};

use crate::{identify_fixture_source, FixtureIdentity, FixtureSourceKind, FixtureWorkspace};

use super::super::super::executable_artifacts::{ExecutableRole, RequiredExecutableArtifact};

pub(super) const CAMERA_ID: &str = "81000000-0000-4000-8000-000000000011";
pub(super) const DISABLED_ROOT_ID: &str = "81000000-0000-4000-8000-000000000012";
pub(super) const FIXTURE_NAME: &str = "editor_authoring";
pub(super) const WORLD_ID: &str = "81000000-0000-4000-8000-000000000001";
pub(super) const WORLD_PATH: &str = "assets/worlds/main.acacia";
pub(super) const WORLD_ROOT_ID: &str = "81000000-0000-4000-8000-000000000010";

pub(super) const EXPECTED_SAVED_WORLD: &str = r#"[node_file]
id = "81000000-0000-4000-8000-000000000001"
name = "main"
format_version = 1

[node_file.settings]
ambient_color = [
    0.0,
    0.0,
    0.0,
]

[[node]]
id = "81000000-0000-4000-8000-000000000010"
name = "World"
order = 0
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    0.0,
    0.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]

[[node]]
id = "81000000-0000-4000-8000-000000000012"
name = "Disabled Root"
order = 1
dimension = "general"

[node.components."acacia.core.Disabled"]

[[node]]
id = "81000000-0000-4000-8000-000000000011"
name = "Main Camera"
order = 0
parent = "81000000-0000-4000-8000-000000000010"
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    2.0,
    -6.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]
"#;

pub(super) struct DirectEditorFixture {
    identity: FixtureIdentity,
    workspace: FixtureWorkspace,
    import_worker: RequiredExecutableArtifact,
    pub(super) session: EditorSession,
}

impl DirectEditorFixture {
    pub(super) fn open() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture immutable editor-authoring fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy editor fixture");
        let import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .expect("bind the exact import worker executable before opening the editor");
        let (session, loaded) =
            EditorSession::open_project(workspace.working_root()).expect("open editor fixture");
        assert_eq!(loaded.name, FIXTURE_NAME);
        assert_eq!(loaded.project_dir, workspace.working_root());
        assert_project_root(&session, workspace.working_root());
        assert_eq!(
            project_session(&session),
            initial_projection(),
            "fixture must open as the reviewed initial projection"
        );
        Self {
            identity,
            workspace,
            import_worker,
            session,
        }
    }

    pub(super) fn working_root(&self) -> &Path {
        self.workspace.working_root()
    }

    pub(super) fn world_path(&self) -> PathBuf {
        self.working_root().join(WORLD_PATH)
    }

    pub(super) fn finish(self) {
        let Self {
            identity,
            workspace,
            import_worker,
            session,
        } = self;
        let scenario_root = workspace.scenario_root().to_owned();
        drop(session);
        workspace
            .remove()
            .expect("remove isolated editor workspace");
        assert!(!scenario_root.exists());
        identity
            .validate_current_source()
            .expect("editor fixture source must remain byte-for-byte immutable");
        import_worker
            .validate_unchanged()
            .expect("editor import worker executable must remain byte-for-byte unchanged");
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SessionProjection {
    project_name: String,
    model: ModelProjection,
    selection: SelectionProjection,
    dirty: DirtyProjection,
    history: HistoryProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ModelProjection {
    world_id: String,
    world_name: String,
    format_version: u32,
    ambient_color_bits: [u32; 3],
    setting_keys: Vec<String>,
    nodes: Vec<NodeProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NodeProjection {
    id: String,
    name: String,
    active: bool,
    parent_id: Option<String>,
    order: i32,
    transform: TransformProjection,
    component_keys: Vec<String>,
    script_keys: Vec<String>,
    reference_count: usize,
    instance: Option<String>,
    has_overrides: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum TransformProjection {
    None,
    TwoD {
        position_bits: [u32; 2],
        rotation_bits: u32,
        scale_bits: [u32; 2],
    },
    ThreeD {
        position_bits: [u32; 3],
        rotation_bits: [u32; 4],
        scale_bits: [u32; 3],
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectionProjection {
    node_id: String,
    node_ids: Vec<String>,
    node_name: String,
    asset_id: String,
    inspector_target_id: String,
    inspector_target_type: String,
    inspector_selection_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DirtyProjection {
    world: bool,
    asset_registry: bool,
    project_settings: bool,
    scripts: bool,
    project: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct HistoryProjection {
    can_undo: bool,
    can_redo: bool,
    undo_label: String,
    redo_label: String,
}

pub(super) fn project_session(session: &EditorSession) -> SessionProjection {
    let snapshot = session.snapshot();
    let node_file = session
        .to_node_file()
        .expect("an open editor project must expose its authored world");
    let authored_ids = node_file
        .nodes
        .iter()
        .map(|node| node.id.to_string())
        .collect::<Vec<_>>();
    let snapshot_ids = snapshot
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        authored_ids, snapshot_ids,
        "fixture has no expanded instances, so public snapshot and authored IDs must agree"
    );

    SessionProjection {
        project_name: snapshot.project_name.clone(),
        model: ModelProjection {
            world_id: node_file.header.id.to_string(),
            world_name: node_file.header.name,
            format_version: node_file.header.format_version,
            ambient_color_bits: bits3(node_file.header.settings.ambient_color),
            setting_keys: node_file.header.settings.extra.keys().cloned().collect(),
            nodes: snapshot.nodes.iter().map(project_node).collect(),
        },
        selection: project_selection(&snapshot),
        dirty: DirtyProjection {
            world: snapshot.dirty_state.world,
            asset_registry: snapshot.dirty_state.asset_registry,
            project_settings: snapshot.dirty_state.project_settings,
            scripts: snapshot.dirty_state.scripts,
            project: snapshot.is_project_dirty,
        },
        history: HistoryProjection {
            can_undo: snapshot.can_undo,
            can_redo: snapshot.can_redo,
            undo_label: snapshot.undo_label,
            redo_label: snapshot.redo_label,
        },
    }
}

fn project_selection(snapshot: &EditorPanelSnapshot) -> SelectionProjection {
    SelectionProjection {
        node_id: snapshot.selected_node_id.clone(),
        node_ids: snapshot.selected_node_ids.clone(),
        node_name: snapshot.selected_node_name.clone(),
        asset_id: snapshot.selected_asset_id.clone(),
        inspector_target_id: snapshot.inspector_target_id.clone(),
        inspector_target_type: snapshot.inspector_target_type.clone(),
        inspector_selection_count: snapshot.inspector_selection_count,
    }
}

fn project_node(node: &Node) -> NodeProjection {
    let transform = match node.dimension {
        NodeDimension::General => {
            assert!(node.transform_2d.is_none());
            TransformProjection::None
        }
        NodeDimension::D2 => {
            let transform = node
                .transform_2d
                .as_ref()
                .expect("a reviewed 2D node must carry Transform2D");
            TransformProjection::TwoD {
                position_bits: bits2(transform.position),
                rotation_bits: transform.rotation.to_bits(),
                scale_bits: bits2(transform.scale),
            }
        }
        NodeDimension::D3 => {
            assert!(node.transform_2d.is_none());
            TransformProjection::ThreeD {
                position_bits: bits3(node.position),
                rotation_bits: bits4(node.rotation),
                scale_bits: bits3(node.scale),
            }
        }
    };
    NodeProjection {
        id: node.id.clone(),
        name: node.name.clone(),
        active: node.active,
        parent_id: node.parent_id.clone(),
        order: node.order,
        transform,
        component_keys: node.components.keys().cloned().collect(),
        script_keys: node.scripts.keys().cloned().collect(),
        reference_count: node.refs.len(),
        instance: node.instance.clone(),
        has_overrides: node.overrides.is_some(),
    }
}

pub(super) fn initial_projection() -> SessionProjection {
    SessionProjection {
        project_name: FIXTURE_NAME.to_owned(),
        model: initial_model(),
        selection: empty_selection(),
        dirty: clean_dirty(),
        history: empty_history(),
    }
}

pub(super) fn created_projection(created_id: &str) -> SessionProjection {
    let mut expected = initial_projection();
    expected.model.nodes.push(three_d_node(
        created_id,
        "Gameplay Root",
        true,
        None,
        2,
        [0.0, 0.0, 0.0],
    ));
    expected.selection = node_selection(created_id, "Gameplay Root");
    expected.dirty = world_dirty();
    expected.history = undo_history("Create node Gameplay Root");
    expected
}

pub(super) fn selected_projection() -> SessionProjection {
    let mut expected = initial_projection();
    expected.selection = node_selection(CAMERA_ID, "Camera");
    expected.history = undo_history("Select node Camera");
    expected
}

pub(super) fn renamed_projection(name: &str) -> SessionProjection {
    let mut expected = initial_projection();
    expected.model.nodes[2].name = name.to_owned();
    expected.dirty = world_dirty();
    expected.history = undo_history("Rename node Camera");
    expected
}

pub(super) fn disabled_projection() -> SessionProjection {
    let mut expected = initial_projection();
    expected.model.nodes[2].active = false;
    expected.model.nodes[2].component_keys = vec!["acacia.core.Disabled".to_owned()];
    expected.dirty = world_dirty();
    expected.history = undo_history("Set Camera active state");
    expected
}

pub(super) fn enabled_projection() -> SessionProjection {
    let mut expected = initial_projection();
    expected.model.nodes[1].active = true;
    expected.model.nodes[1].component_keys.clear();
    expected.dirty = world_dirty();
    expected.history = undo_history("Set Disabled Root active state");
    expected
}

pub(super) fn undone_rename_projection() -> SessionProjection {
    let mut expected = initial_projection();
    expected.history = HistoryProjection {
        can_undo: false,
        can_redo: true,
        undo_label: String::new(),
        redo_label: "Rename node Camera".to_owned(),
    };
    expected
}

pub(super) fn reopened_saved_projection() -> SessionProjection {
    let mut expected = initial_projection();
    expected.model.nodes[2].name = "Main Camera".to_owned();
    expected
}

pub(super) fn saved_projection() -> SessionProjection {
    let mut expected = reopened_saved_projection();
    expected.history = undo_history("Rename node Camera");
    expected
}

fn initial_model() -> ModelProjection {
    ModelProjection {
        world_id: WORLD_ID.to_owned(),
        world_name: "main".to_owned(),
        format_version: 1,
        ambient_color_bits: bits3([0.0, 0.0, 0.0]),
        setting_keys: Vec::new(),
        nodes: vec![
            three_d_node(WORLD_ROOT_ID, "World", true, None, 0, [0.0, 0.0, 0.0]),
            NodeProjection {
                id: DISABLED_ROOT_ID.to_owned(),
                name: "Disabled Root".to_owned(),
                active: false,
                parent_id: None,
                order: 1,
                transform: TransformProjection::None,
                component_keys: vec!["acacia.core.Disabled".to_owned()],
                script_keys: Vec::new(),
                reference_count: 0,
                instance: None,
                has_overrides: false,
            },
            three_d_node(
                CAMERA_ID,
                "Camera",
                true,
                Some(WORLD_ROOT_ID),
                0,
                [0.0, 2.0, -6.0],
            ),
        ],
    }
}

fn three_d_node(
    id: &str,
    name: &str,
    active: bool,
    parent_id: Option<&str>,
    order: i32,
    position: [f32; 3],
) -> NodeProjection {
    NodeProjection {
        id: id.to_owned(),
        name: name.to_owned(),
        active,
        parent_id: parent_id.map(str::to_owned),
        order,
        transform: TransformProjection::ThreeD {
            position_bits: bits3(position),
            rotation_bits: bits4([0.0, 0.0, 0.0, 1.0]),
            scale_bits: bits3([1.0, 1.0, 1.0]),
        },
        component_keys: Vec::new(),
        script_keys: Vec::new(),
        reference_count: 0,
        instance: None,
        has_overrides: false,
    }
}

fn node_selection(id: &str, name: &str) -> SelectionProjection {
    SelectionProjection {
        node_id: id.to_owned(),
        node_ids: vec![id.to_owned()],
        node_name: name.to_owned(),
        asset_id: String::new(),
        inspector_target_id: id.to_owned(),
        inspector_target_type: "node".to_owned(),
        inspector_selection_count: 1,
    }
}

fn empty_selection() -> SelectionProjection {
    SelectionProjection {
        node_id: String::new(),
        node_ids: Vec::new(),
        node_name: String::new(),
        asset_id: String::new(),
        inspector_target_id: String::new(),
        inspector_target_type: "none".to_owned(),
        inspector_selection_count: 0,
    }
}

const fn clean_dirty() -> DirtyProjection {
    DirtyProjection {
        world: false,
        asset_registry: false,
        project_settings: false,
        scripts: false,
        project: false,
    }
}

const fn world_dirty() -> DirtyProjection {
    DirtyProjection {
        world: true,
        asset_registry: false,
        project_settings: false,
        scripts: false,
        project: true,
    }
}

fn empty_history() -> HistoryProjection {
    HistoryProjection {
        can_undo: false,
        can_redo: false,
        undo_label: String::new(),
        redo_label: String::new(),
    }
}

fn undo_history(label: &str) -> HistoryProjection {
    HistoryProjection {
        can_undo: true,
        can_redo: false,
        undo_label: label.to_owned(),
        redo_label: String::new(),
    }
}

pub(super) fn assert_project_root(session: &EditorSession, root: &Path) {
    let snapshot = session.snapshot();
    assert_eq!(snapshot.project_path, root.display().to_string());
    assert_eq!(session.project_path(), root.display().to_string());
    assert_eq!(session.world_document_path(), Some(WORLD_PATH));
    assert_eq!(session.world_document_name(), Some("main"));
}

pub(super) fn assert_plain_success(
    result: &EditorCommandResult,
    expected_source: &str,
    expected_hints: &[EditorRefreshHint],
) {
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.source, expected_source);
    assert_eq!(result.error_kind, None);
    assert_eq!(result.refresh_hints.as_slice(), expected_hints);
    assert!(result.history_replay.is_none());
}

pub(super) fn assert_canonical_generated_node_id(id: &str) {
    let bytes = id.as_bytes();
    assert_eq!(bytes.len(), 36);
    assert_eq!(&bytes[8..9], b"-");
    assert_eq!(&bytes[13..14], b"-");
    assert_eq!(&bytes[18..19], b"-");
    assert_eq!(&bytes[23..24], b"-");
    assert_eq!(bytes[14], b'4', "node identity must be UUID version 4");
    assert!(
        matches!(bytes[19], b'8' | b'9' | b'a' | b'b'),
        "node identity must carry an RFC 4122 variant"
    );
    assert!(bytes.iter().enumerate().all(|(index, byte)| {
        let value = *byte;
        matches!(index, 8 | 13 | 18 | 23) || value.is_ascii_digit() || matches!(value, b'a'..=b'f')
    }));
    assert!(![WORLD_ROOT_ID, CAMERA_ID, DISABLED_ROOT_ID].contains(&id));
}

pub(super) fn read_world_bytes(fixture: &DirectEditorFixture) -> Vec<u8> {
    fs::read(fixture.world_path()).expect("read isolated editor world")
}

const fn bits2(values: [f32; 2]) -> [u32; 2] {
    [values[0].to_bits(), values[1].to_bits()]
}

const fn bits3(values: [f32; 3]) -> [u32; 3] {
    [
        values[0].to_bits(),
        values[1].to_bits(),
        values[2].to_bits(),
    ]
}

const fn bits4(values: [f32; 4]) -> [u32; 4] {
    [
        values[0].to_bits(),
        values[1].to_bits(),
        values[2].to_bits(),
        values[3].to_bits(),
    ]
}
