use std::path::Path;

use acacia_editor::{
    session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession},
    state::{EditorPanelSnapshot, Node, NodeDimension},
};
use acacia_editor_protocol::EditorHostResponse;
use serde::Deserialize;

use super::fixture::{
    CAMERA_ID, DISABLED_ROOT_ID, PROJECT_NAME, WORLD_ID, WORLD_PATH, WORLD_ROOT_ID,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SessionProjection {
    pub(super) project_name: String,
    pub(super) model: ModelProjection,
    pub(super) selection: SelectionProjection,
    pub(super) dirty: DirtyProjection,
    pub(super) history: HistoryProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ModelProjection {
    world_id: String,
    world_name: String,
    format_version: u32,
    ambient_color_bits: [u32; 3],
    setting_keys: Vec<String>,
    pub(super) nodes: Vec<NodeProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct NodeProjection {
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
pub(super) struct SelectionProjection {
    node_id: String,
    node_ids: Vec<String>,
    node_name: String,
    asset_id: String,
    inspector_target_id: String,
    inspector_target_type: String,
    inspector_selection_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct DirtyProjection {
    pub(super) world: bool,
    pub(super) asset_registry: bool,
    pub(super) project_settings: bool,
    pub(super) scripts: bool,
    pub(super) project: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HistoryProjection {
    can_undo: bool,
    can_redo: bool,
    undo_label: String,
    redo_label: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProtocolProjection {
    project_name: String,
    nodes: Vec<ProtocolNodeProjection>,
    selected_node_id: String,
    selected_node_name: String,
    is_world_dirty: bool,
    is_asset_registry_dirty: bool,
    is_project_settings_dirty: bool,
    are_scripts_dirty: bool,
    is_project_dirty: bool,
    can_save_world: bool,
    can_undo: bool,
    can_redo: bool,
    undo_label: String,
    redo_label: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProtocolNodeProjection {
    node: String,
    name: String,
    parent: Option<String>,
    sibling_index: i64,
    is_active: bool,
}

pub(super) fn capture_session(session: &EditorSession) -> Result<SessionProjection, String> {
    let snapshot = session.snapshot();
    let node_file = session
        .to_node_file()
        .map_err(|error| format!("project open editor world: {error}"))?;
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
    if authored_ids != snapshot_ids {
        return Err(format!(
            "public snapshot node IDs {snapshot_ids:?} differ from authored IDs {authored_ids:?}"
        ));
    }
    Ok(SessionProjection {
        project_name: snapshot.project_name.clone(),
        model: ModelProjection {
            world_id: node_file.header.id.to_string(),
            world_name: node_file.header.name,
            format_version: node_file.header.format_version,
            ambient_color_bits: bits3(node_file.header.settings.ambient_color),
            setting_keys: node_file.header.settings.extra.keys().cloned().collect(),
            nodes: snapshot
                .nodes
                .iter()
                .map(project_node)
                .collect::<Result<Vec<_>, _>>()?,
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
    })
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

fn project_node(node: &Node) -> Result<NodeProjection, String> {
    let transform = match node.dimension {
        NodeDimension::General => {
            if node.transform_2d.is_some() {
                return Err(format!(
                    "general node `{}` unexpectedly exposes Transform2D",
                    node.id
                ));
            }
            TransformProjection::None
        }
        NodeDimension::D2 => {
            let transform = node
                .transform_2d
                .as_ref()
                .ok_or_else(|| format!("reviewed 2D node `{}` has no Transform2D", node.id))?;
            TransformProjection::TwoD {
                position_bits: bits2(transform.position),
                rotation_bits: transform.rotation.to_bits(),
                scale_bits: bits2(transform.scale),
            }
        }
        NodeDimension::D3 => {
            if node.transform_2d.is_some() {
                return Err(format!(
                    "3D node `{}` unexpectedly exposes Transform2D",
                    node.id
                ));
            }
            TransformProjection::ThreeD {
                position_bits: bits3(node.position),
                rotation_bits: bits4(node.rotation),
                scale_bits: bits3(node.scale),
            }
        }
    };
    Ok(NodeProjection {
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
    })
}

pub(super) fn protocol_projection(
    response: &EditorHostResponse,
) -> Result<ProtocolProjection, String> {
    if let Some(error) = &response.error {
        return Err(format!("snapshot response returned {error:?}"));
    }
    if !response.message.is_empty() || !response.refresh_hints.is_empty() {
        return Err(format!(
            "snapshot response carried message {:?} or refresh hints {:?}",
            response.message, response.refresh_hints
        ));
    }
    let value = response
        .value
        .as_ref()
        .ok_or_else(|| "snapshot response returned no value".to_owned())?;
    serde_json::from_value(
        serde_json::to_value(value)
            .map_err(|error| format!("encode public editor snapshot value: {error}"))?,
    )
    .map_err(|error| format!("project reviewed fields from public editor snapshot: {error}"))
}

pub(super) fn initial_projection() -> SessionProjection {
    SessionProjection {
        project_name: PROJECT_NAME.to_owned(),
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

pub(super) fn expected_protocol_initial() -> ProtocolProjection {
    expected_protocol_projection(
        vec![
            protocol_node(WORLD_ROOT_ID, "World", None, 0, true),
            protocol_node(DISABLED_ROOT_ID, "Disabled Root", None, 1, false),
            protocol_node(CAMERA_ID, "Camera", Some(WORLD_ROOT_ID), 0, true),
        ],
        "",
        "",
        false,
        false,
        "",
    )
}

pub(super) fn expected_protocol_edited() -> ProtocolProjection {
    expected_protocol_projection(
        vec![
            protocol_node(WORLD_ROOT_ID, "World", None, 0, true),
            protocol_node(DISABLED_ROOT_ID, "Disabled Root", None, 1, true),
            protocol_node(CAMERA_ID, "Main Camera", Some(WORLD_ROOT_ID), 0, true),
        ],
        CAMERA_ID,
        "Main Camera",
        true,
        true,
        "Set Disabled Root active state",
    )
}

pub(super) fn qualify_project_root(session: &EditorSession, root: &Path) -> Result<(), String> {
    let snapshot = session.snapshot();
    let expected = root.display().to_string();
    if snapshot.project_path != expected
        || session.project_path() != expected
        || session.world_document_path() != Some(WORLD_PATH)
        || session.world_document_name() != Some("main")
    {
        return Err(format!(
            "editor project identity mismatch: snapshot_path={:?}, session_path={:?}, \
             document_path={:?}, document_name={:?}, expected_root={expected:?}",
            snapshot.project_path,
            session.project_path(),
            session.world_document_path(),
            session.world_document_name()
        ));
    }
    Ok(())
}

pub(super) fn qualify_plain_success(
    result: &EditorCommandResult,
    expected_source: &str,
    expected_hints: &[EditorRefreshHint],
) -> Result<(), String> {
    if result.status != EditorCommandStatus::Succeeded
        || result.source != expected_source
        || result.error_kind.is_some()
        || result.refresh_hints != expected_hints
        || result.history_replay.is_some()
    {
        return Err(format!(
            "editor command result mismatch: observed {result:?}, expected source \
             {expected_source:?}, hints {expected_hints:?}, success without error or history replay"
        ));
    }
    Ok(())
}

pub(super) fn qualify_canonical_generated_node_id(id: &str) -> Result<(), String> {
    let bytes = id.as_bytes();
    let canonical = bytes.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .all(|index| bytes.get(index) == Some(&b'-'))
        && bytes.get(14) == Some(&b'4')
        && bytes
            .get(19)
            .is_some_and(|value| matches!(value, b'8' | b'9' | b'a' | b'b'))
        && bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 8 | 13 | 18 | 23)
                || byte.is_ascii_digit()
                || matches!(byte, b'a'..=b'f')
        })
        && ![WORLD_ROOT_ID, CAMERA_ID, DISABLED_ROOT_ID].contains(&id);
    if canonical {
        Ok(())
    } else {
        Err(format!(
            "created node identity `{id}` is not a distinct lowercase RFC 4122 UUIDv4"
        ))
    }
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

fn expected_protocol_projection(
    nodes: Vec<ProtocolNodeProjection>,
    selected_node_id: &str,
    selected_node_name: &str,
    is_world_dirty: bool,
    can_undo: bool,
    undo_label: &str,
) -> ProtocolProjection {
    ProtocolProjection {
        project_name: PROJECT_NAME.to_owned(),
        nodes,
        selected_node_id: selected_node_id.to_owned(),
        selected_node_name: selected_node_name.to_owned(),
        is_world_dirty,
        is_asset_registry_dirty: false,
        is_project_settings_dirty: false,
        are_scripts_dirty: false,
        is_project_dirty: is_world_dirty,
        can_save_world: true,
        can_undo,
        can_redo: false,
        undo_label: undo_label.to_owned(),
        redo_label: String::new(),
    }
}

fn protocol_node(
    node: &str,
    name: &str,
    parent: Option<&str>,
    sibling_index: i64,
    is_active: bool,
) -> ProtocolNodeProjection {
    ProtocolNodeProjection {
        node: node.to_owned(),
        name: name.to_owned(),
        parent: parent.map(str::to_owned),
        sibling_index,
        is_active,
    }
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
