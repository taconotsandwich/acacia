use acacia_editor::{
    session::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    },
    state::{EditorPanelSnapshot, Node},
};
use acacia_node::{NodeDimension, NodeFile};

use super::protocol::{
    CallbackCommandProjection, CallbackErrorKind, CallbackRefreshHint, CallbackStateProjection,
    CallbackStatus, DirtyProjection, DriverErrorCode, DriverErrorProjection, HistoryProjection,
    NodeDimensionProjection, NodeTransformProjection, SelectionProjection, WorldNodeProjection,
    WorldProjection,
};

#[derive(Clone, Debug)]
pub(super) struct WorldMetadata {
    id: String,
    name: String,
    format_version: u32,
    ambient_color_bits: [u32; 3],
    setting_keys: Vec<String>,
}

impl WorldMetadata {
    pub(super) fn from_node_file(file: &NodeFile) -> Self {
        Self {
            id: file.header.id.to_string(),
            name: file.header.name.clone(),
            format_version: file.header.format_version,
            ambient_color_bits: bits3(file.header.settings.ambient_color),
            setting_keys: file.header.settings.extra.keys().cloned().collect(),
        }
    }
}

pub(super) fn project_state(
    snapshot: &EditorPanelSnapshot,
    metadata: &WorldMetadata,
) -> Result<CallbackStateProjection, DriverErrorProjection> {
    let nodes = snapshot
        .nodes
        .iter()
        .map(project_node)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CallbackStateProjection {
        world: WorldProjection {
            id: metadata.id.clone(),
            name: metadata.name.clone(),
            format_version: metadata.format_version,
            ambient_color_bits: metadata.ambient_color_bits,
            setting_keys: metadata.setting_keys.clone(),
            nodes,
        },
        selection: SelectionProjection {
            node_id: snapshot.selected_node_id.clone(),
            node_ids: snapshot.selected_node_ids.clone(),
            node_name: snapshot.selected_node_name.clone(),
            asset_id: snapshot.selected_asset_id.clone(),
            inspector_target_id: snapshot.inspector_target_id.clone(),
            inspector_target_type: snapshot.inspector_target_type.clone(),
            inspector_selection_count: snapshot.inspector_selection_count,
        },
        history: HistoryProjection {
            can_undo: snapshot.can_undo,
            can_redo: snapshot.can_redo,
            undo_label: snapshot.undo_label.clone(),
            redo_label: snapshot.redo_label.clone(),
        },
        dirty: DirtyProjection {
            world: snapshot.is_world_dirty,
            asset_registry: snapshot.is_asset_registry_dirty,
            project_settings: snapshot.is_project_settings_dirty,
            scripts: snapshot.are_scripts_dirty,
            project: snapshot.is_project_dirty,
        },
    })
}

pub(super) fn project_command(result: EditorCommandResult) -> CallbackCommandProjection {
    CallbackCommandProjection {
        status: match result.status {
            EditorCommandStatus::Succeeded => CallbackStatus::Succeeded,
            EditorCommandStatus::Failed => CallbackStatus::Failed,
            EditorCommandStatus::NoOp => CallbackStatus::NoOp,
        },
        message: result.message,
        source: result.source,
        error_kind: result.error_kind.map(project_error_kind),
        refresh_hints: result
            .refresh_hints
            .into_iter()
            .map(project_refresh_hint)
            .collect(),
        has_history_replay: result.history_replay.is_some(),
    }
}

fn project_node(node: &Node) -> Result<WorldNodeProjection, DriverErrorProjection> {
    let (dimension, transform) = match node.dimension {
        NodeDimension::General => (
            NodeDimensionProjection::General,
            NodeTransformProjection::None,
        ),
        NodeDimension::D2 => {
            let transform = node.transform_2d.as_ref().ok_or_else(|| {
                DriverErrorProjection::new(
                    DriverErrorCode::ProjectionFailed,
                    format!("2D node '{}' has no 2D transform", node.id),
                )
            })?;
            (
                NodeDimensionProjection::TwoD,
                NodeTransformProjection::TwoD {
                    position_bits: bits2(transform.position),
                    rotation_bits: transform.rotation.to_bits(),
                    scale_bits: bits2(transform.scale),
                },
            )
        }
        NodeDimension::D3 => (
            NodeDimensionProjection::ThreeD,
            NodeTransformProjection::ThreeD {
                position_bits: bits3(node.position),
                rotation_bits: bits4(node.rotation),
                scale_bits: bits3(node.scale),
            },
        ),
    };
    Ok(WorldNodeProjection {
        id: node.id.clone(),
        name: node.name.clone(),
        active: node.active,
        parent_id: node.parent_id.clone(),
        order: node.order,
        dimension,
        transform,
        component_keys: node.components.keys().cloned().collect(),
        script_keys: node.scripts.keys().cloned().collect(),
        reference_count: node.refs.len(),
        instance: node.instance.clone(),
        has_overrides: node.overrides.is_some(),
    })
}

fn project_error_kind(kind: EditorCommandErrorKind) -> CallbackErrorKind {
    match kind {
        EditorCommandErrorKind::Project => CallbackErrorKind::Project,
        EditorCommandErrorKind::State => CallbackErrorKind::State,
        EditorCommandErrorKind::Asset => CallbackErrorKind::Asset,
        EditorCommandErrorKind::Validation => CallbackErrorKind::Validation,
        EditorCommandErrorKind::ExternalTool => CallbackErrorKind::ExternalTool,
        EditorCommandErrorKind::Io => CallbackErrorKind::Io,
        EditorCommandErrorKind::Unknown => CallbackErrorKind::Unknown,
    }
}

fn project_refresh_hint(hint: EditorRefreshHint) -> CallbackRefreshHint {
    match hint {
        EditorRefreshHint::World => CallbackRefreshHint::World,
        EditorRefreshHint::Assets => CallbackRefreshHint::Assets,
        EditorRefreshHint::Inspector => CallbackRefreshHint::Inspector,
        EditorRefreshHint::Console => CallbackRefreshHint::Console,
        EditorRefreshHint::History => CallbackRefreshHint::History,
        EditorRefreshHint::Project => CallbackRefreshHint::Project,
        EditorRefreshHint::Jobs => CallbackRefreshHint::Jobs,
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
