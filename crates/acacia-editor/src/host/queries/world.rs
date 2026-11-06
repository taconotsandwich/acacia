//! World and world-document queries answered from a published snapshot.

use acacia_editor_protocol::routes::{WorldDocumentRoute, WorldRoute};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_node::TransformData2D;

use crate::host::{no_world_document_response, object, string_arg, world_node_value_with_children};
use crate::state::{EditorPanelSnapshot, NodeDimension};

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: WorldRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        WorldRoute::WorldSelectionNodes => selection_nodes(snapshot),
        WorldRoute::WorldSelectionActive => selection_active(snapshot),
        WorldRoute::WorldWorldNodesGetRootNodes => root_nodes(snapshot),
        WorldRoute::WorldWorldNodesGetChildren => node_children(snapshot, request),
        WorldRoute::WorldWorldNodesGetNode => world_node(snapshot, request),
        WorldRoute::WorldWorldNodesGetTransform2D => node_transform_2d(snapshot, request),
        WorldRoute::WorldWorldNodesGetTransform3D => node_transform_3d(snapshot, request),
        WorldRoute::WorldWorldNodesFindByName => find_node_by_name(snapshot, request),
        _ => return None,
    })
}

pub(in crate::host) fn answer_document(
    snapshot: &EditorPanelSnapshot,
    route: WorldDocumentRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        WorldDocumentRoute::WorldWorldDocumentCurrent => document_current(snapshot),
        WorldDocumentRoute::WorldWorldDocumentPath => document_path(snapshot, request),
        WorldDocumentRoute::WorldWorldDocumentName => document_name(snapshot, request),
        WorldDocumentRoute::WorldWorldDocumentIsDirty => document_is_dirty(snapshot, request),
        WorldDocumentRoute::WorldWorldDocumentRoots => document_roots(snapshot, request),
        _ => return None,
    })
}

pub(in crate::host) fn selection_nodes(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(
        snapshot
            .selected_node_ids
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect(),
    )))
}

pub(in crate::host) fn selection_active(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(if snapshot.selected_node_id.is_empty() {
        EditorHostValue::Null
    } else {
        snapshot.selected_node_id.clone().into()
    }))
}

pub(in crate::host) fn root_nodes(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    let roots = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .cloned()
        .map(|node| world_node_value_with_children(snapshot, node))
        .collect::<Vec<_>>();
    EditorHostResponse::success(Some(EditorHostValue::List(roots)))
}

pub(in crate::host) fn node_children(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    if !snapshot.nodes.iter().any(|node| node.id == node_id) {
        return missing_node_response(&node_id);
    }
    let children = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(node_id.as_str()))
        .cloned()
        .map(|node| world_node_value_with_children(snapshot, node))
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(children)))
}

pub(in crate::host) fn world_node(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let Some(node) = snapshot
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .cloned()
    else {
        return missing_node_response(&node_id);
    };
    EditorHostResponse::success(Some(world_node_value_with_children(snapshot, node)))
}

pub(in crate::host) fn find_node_by_name(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let name = match string_arg(request, "name") {
        Ok(name) => name,
        Err(response) => return response,
    };
    let value = snapshot
        .nodes
        .iter()
        .find(|node| node.name == name)
        .map(|node| node.id.clone().into())
        .unwrap_or(EditorHostValue::Null);
    EditorHostResponse::success(Some(value))
}

pub(in crate::host) fn node_transform_2d(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == node_id) else {
        return missing_node_response(&node_id);
    };
    if node.dimension != NodeDimension::D2 {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            match node.dimension {
                NodeDimension::General => "a general node has no transform of any kind".to_string(),
                NodeDimension::D3 => "3D nodes must be read through GetTransform3D".to_string(),
                NodeDimension::D2 => unreachable!(),
            },
        );
    }
    let transform = node.transform_2d.clone().unwrap_or_default();
    let world_space = match request.arguments.get("worldSpace") {
        None => false,
        Some(EditorHostValue::Bool(value)) => *value,
        Some(_) => {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "worldSpace must be a bool".to_string(),
            );
        }
    };
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    if world_space {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "World-space 2D transforms require acacia-rendering2d".to_string(),
        );
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    let transform = if world_space {
        let mut chain = vec![transform.clone()];
        let mut parent = node.parent_id.as_deref();
        let mut visited = std::collections::HashSet::from([node.id.as_str()]);
        while let Some(id) = parent {
            if !visited.insert(id) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    "The node hierarchy contains a cycle".to_string(),
                );
            }
            let Some(ancestor) = snapshot.nodes.iter().find(|node| node.id == id) else {
                break;
            };
            if ancestor.dimension != NodeDimension::D2 {
                break;
            }
            chain.push(ancestor.transform_2d.clone().unwrap_or_default());
            parent = ancestor.parent_id.as_deref();
        }
        let mut locals = chain
            .into_iter()
            .rev()
            .map(|local| acacia_ecs::LocalTransform2D {
                position: local.position.into(),
                rotation: local.rotation,
                scale: local.scale.into(),
            });
        let mut global = locals.next().expect("the target is a 2D node").to_global();
        for local in locals {
            global = global.combined_with_local(&local);
        }
        TransformData2D {
            position: global.position.to_array(),
            rotation: global.rotation,
            scale: global.scale.to_array(),
        }
    } else {
        transform
    };
    EditorHostResponse::success(Some(transform_2d_value(&transform)))
}

pub(in crate::host) fn node_transform_3d(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == node_id) else {
        return missing_node_response(&node_id);
    };
    if node.dimension != NodeDimension::D3 {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            match node.dimension {
                NodeDimension::General => "a general node has no transform of any kind".to_string(),
                NodeDimension::D2 => "2D nodes must be read through GetTransform2D".to_string(),
                NodeDimension::D3 => unreachable!(),
            },
        );
    }
    let Some((position, rotation, scale)) = node.transform_3d_shape() else {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            "3D node did not expose a 3D transform".to_string(),
        );
    };
    let world_space = match request.arguments.get("worldSpace") {
        None => false,
        Some(EditorHostValue::Bool(value)) => *value,
        Some(_) => {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "worldSpace must be a bool".to_string(),
            );
        }
    };
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    if world_space {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "World-space 3D transforms require acacia-rendering3d".to_string(),
        );
    }
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let (position, rotation, scale) = if world_space {
        let mut chain = vec![node];
        let mut parent = node.parent_id.as_deref();
        let mut visited = std::collections::HashSet::from([node.id.as_str()]);
        while let Some(id) = parent {
            if !visited.insert(id) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    "The node hierarchy contains a cycle".to_string(),
                );
            }
            let Some(ancestor) = snapshot.nodes.iter().find(|node| node.id == id) else {
                break;
            };
            if ancestor.dimension != NodeDimension::D3 {
                break;
            }
            chain.push(ancestor);
            parent = ancestor.parent_id.as_deref();
        }
        let mut locals = chain
            .into_iter()
            .rev()
            .map(|local| acacia_ecs::LocalTransform3D {
                position: local.position.into(),
                rotation: glam::Quat::from_array(local.rotation),
                scale: local.scale.into(),
            });
        let mut global = locals.next().expect("the target is a 3D node").to_global();
        for local in locals {
            global = global.combined_with_local(&local);
        }
        (
            global.position.to_array(),
            global.rotation.to_array(),
            global.scale.to_array(),
        )
    } else {
        (position, rotation, scale)
    };
    EditorHostResponse::success(Some(transform_value(position, rotation, scale)))
}

pub(in crate::host) fn document_current(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(
        current_world_document_value(snapshot).unwrap_or(EditorHostValue::Null),
    ))
}

pub(in crate::host) fn document_path(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if let Err(response) = validate_world_document_id_arg(snapshot, request) {
        return response;
    }
    let Some(path) = snapshot.world_document_path.as_ref() else {
        return no_world_document_response();
    };
    EditorHostResponse::success(Some(path.clone().into()))
}

pub(in crate::host) fn document_name(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if let Err(response) = validate_world_document_id_arg(snapshot, request) {
        return response;
    }
    let Some(name) = snapshot.world_document_name.as_ref() else {
        return no_world_document_response();
    };
    EditorHostResponse::success(Some(name.clone().into()))
}

pub(in crate::host) fn document_is_dirty(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if let Err(response) = validate_world_document_id_arg(snapshot, request) {
        return response;
    }
    EditorHostResponse::success(Some(snapshot.is_world_dirty.into()))
}

pub(in crate::host) fn document_roots(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if let Err(response) = validate_world_document_id_arg(snapshot, request) {
        return response;
    }
    let roots = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .map(|node| EditorHostValue::String(node.id.clone()))
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(roots)))
}

/// The open world document as `{ id, path, name }`. The project-relative path
/// doubles as the document id on the wire.
pub(in crate::host) fn current_world_document_value(
    snapshot: &EditorPanelSnapshot,
) -> Option<EditorHostValue> {
    let path = snapshot.world_document_path.clone()?;
    let name = snapshot.world_document_name.clone()?;
    Some(object([
        ("id", path.clone().into()),
        ("path", path.into()),
        ("name", name.into()),
    ]))
}

fn validate_world_document_id_arg(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> Result<(), EditorHostResponse> {
    let id = string_arg(request, "id")?;
    let Some(current_id) = snapshot.world_document_path.as_deref() else {
        return Err(no_world_document_response());
    };
    if id == current_id {
        Ok(())
    } else {
        Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("World document '{id}' is not the active world document '{current_id}'."),
        ))
    }
}

fn missing_node_response(node_id: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!("Node '{node_id}' was not found."),
    )
}

fn transform_value(position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> EditorHostValue {
    object([
        ("position", f32_list(position)),
        ("rotation", f32_list(rotation)),
        ("scale", f32_list(scale)),
    ])
}

fn transform_2d_value(transform: &TransformData2D) -> EditorHostValue {
    object([
        ("position", f32_list(transform.position)),
        (
            "rotation",
            EditorHostValue::F64(f64::from(transform.rotation)),
        ),
        ("scale", f32_list(transform.scale)),
    ])
}

fn f32_list<const N: usize>(values: [f32; N]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .into_iter()
            .map(|value| EditorHostValue::F64(f64::from(value)))
            .collect(),
    )
}
