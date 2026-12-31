use std::collections::HashMap;
use std::sync::Arc;

use acacia_node::TransformData2D;

use super::{EditorStateError, Node};

pub(super) fn normalize_script_name(value: &str) -> Result<String, EditorStateError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(EditorStateError::InvalidScriptName(value.to_string()));
    }

    let separator = if value.contains("::") { "::" } else { "." };
    for part in value.split(separator) {
        if !is_script_identifier(part) {
            return Err(EditorStateError::InvalidScriptName(value.to_string()));
        }
    }

    Ok(value.to_string())
}

pub(super) fn attached_script_key(node: &Node, script_name: &str) -> Option<String> {
    node.scripts.contains_key(script_name).then(|| script_name.to_string())
}

fn is_script_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }

    chars.all(|value| value == '_' || value.is_ascii_alphanumeric())
}

pub(super) fn validate_node_graph(nodes: &[Arc<Node>]) -> Result<(), EditorStateError> {
    // Where each id stands in `nodes`, so an id is hashed once as a node and
    // once as a parent, and the walks below follow places, not ids.
    let mut place_by_id = HashMap::with_capacity(nodes.len());
    for (place, node) in nodes.iter().enumerate() {
        if place_by_id.insert(node.id.as_str(), place).is_some() {
            return Err(EditorStateError::DuplicateNodeId(node.id.clone()));
        }
    }

    let root_count = nodes.iter().filter(|node| node.parent_id.is_none()).count();
    if root_count == 0 {
        return Err(EditorStateError::InvalidRootCount(root_count));
    }

    let mut parents = Vec::with_capacity(nodes.len());
    for node in nodes {
        validate_node_name(&node.id, &node.name)?;
        validate_node_transform(node)?;
        let parent = match &node.parent_id {
            Some(parent_id) => {
                Some(
                    *place_by_id
                        .get(parent_id.as_str())
                        .ok_or_else(|| EditorStateError::MissingParent {
                            node_id: node.id.clone(),
                            parent_id: parent_id.clone(),
                        })?,
                )
            }
            None => None,
        };
        parents.push(parent);
    }

    // A node under a root has fewer ancestors than there are nodes. One with
    // as many is in a cycle, or under one.
    for (place, node) in nodes.iter().enumerate() {
        let mut ancestors = 0;
        let mut cursor = parents[place];
        while let Some(parent) = cursor {
            ancestors += 1;
            if ancestors == nodes.len() {
                return Err(EditorStateError::CyclicHierarchy(node.id.clone()));
            }
            cursor = parents[parent];
        }
    }

    Ok(())
}

pub(super) fn validate_node_name(node_id: &str, name: &str) -> Result<(), EditorStateError> {
    acacia_node::name::validate(name).map_err(|message| EditorStateError::InvalidNodeName {
        node_id: node_id.to_string(),
        message: message.to_string(),
    })
}

/// Project a 3D transform onto the 2D plane for a node being created under a 2D
/// parent. Position maps x/y, scale maps x/y, and rotation takes the Z-axis angle.
pub(super) fn transform_2d_from_transform_3d(
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
) -> TransformData2D {
    let [_qx, _qy, qz, qw] = rotation;
    TransformData2D {
        position: [position[0], position[1]],
        rotation: 2.0 * qz.atan2(qw),
        scale: [scale[0], scale[1]],
    }
}

/// Lift a 2D transform back into the 3D wire shape the protocol speaks.
pub(super) fn transform_3d_from_transform_2d(transform: &TransformData2D) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let half = transform.rotation * 0.5;
    (
        [transform.position[0], transform.position[1], 0.0],
        [0.0, 0.0, half.sin(), half.cos()],
        [transform.scale[0], transform.scale[1], 1.0],
    )
}

pub(super) fn validate_node_transform(node: &Node) -> Result<(), EditorStateError> {
    const MIN_QUAT_LENGTH_SQUARED: f32 = 1.0e-12;

    validate_finite_vec(&node.id, "position", &node.position)?;
    validate_finite_vec(&node.id, "rotation", &node.rotation)?;
    validate_finite_vec(&node.id, "scale", &node.scale)?;

    let length_squared = node.rotation.iter().map(|value| value * value).sum::<f32>();
    if length_squared <= MIN_QUAT_LENGTH_SQUARED {
        return Err(EditorStateError::InvalidTransform {
            node_id: node.id.clone(),
            message: "rotation quaternion must have non-zero length".to_string(),
        });
    }

    Ok(())
}

pub(super) fn validate_node_transform_2d(node_id: &str, transform: &TransformData2D) -> Result<(), EditorStateError> {
    validate_finite_vec(node_id, "position", &transform.position)?;
    validate_finite_vec(node_id, "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(EditorStateError::InvalidTransform {
            node_id: node_id.to_string(),
            message: "rotation must be a finite angle".to_string(),
        });
    }
    Ok(())
}

fn validate_finite_vec<const N: usize>(node_id: &str, field: &str, values: &[f32; N]) -> Result<(), EditorStateError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(EditorStateError::InvalidTransform {
                node_id: node_id.to_string(),
                message: format!("{field}[{index}] must be finite, got {value}"),
            });
        }
    }

    Ok(())
}

pub(super) fn truncate_utf8(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }

    let mut boundary = max_bytes;
    while !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    &value[..boundary]
}
