//! What the tool reads from and writes to the open world, through the routes
//! the Inspector uses.

use acacia_editor_protocol::routes::api::{
    EDITOR_SESSION_INSPECTOR_INSPECT, EDITOR_SESSION_INSPECTOR_SET_VALUE, EDITOR_SESSION_SELECTION_ACTIVE,
    EDITOR_SESSION_WORLD_NODES_GET_CHILDREN, EDITOR_SESSION_WORLD_NODES_GET_NODE,
    EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D,
    EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
};
use acacia_editor_rs::{EditorContext, EditorContextError, PropertyValue};
use serde_json::{Value, json};

use super::{
    fields::Fields,
    geometry::{Pose, Pose2D, WorldPose},
    handle::FieldValue,
};

/// One component a node holds and its values.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Attached {
    pub(crate) component: String,
    pub(crate) enabled: bool,
    pub(crate) fields: Fields,
}

/// The node the tool works on, where it is and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Selected {
    pub(crate) node: String,
    pub(crate) pose: WorldPose,
    pub(crate) attached: Vec<Attached>,
}

/// One node of the open world and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorldNode {
    pub(crate) node: String,
    pub(crate) name: String,
    pub(crate) attached: Vec<Attached>,
}

/// The active selected node.
pub(crate) fn active() -> Result<Option<String>, EditorContextError> {
    let active = EditorContext::current()?.invoke(EDITOR_SESSION_SELECTION_ACTIVE, json!({}))?;
    Ok(active.as_str().map(str::to_owned))
}

/// The components `node` holds.
pub(crate) fn inspected(node: &str) -> Result<Vec<Attached>, EditorContextError> {
    let inspected = EditorContext::current()?.invoke(EDITOR_SESSION_INSPECTOR_INSPECT, json!({ "node": node }))?;
    Ok(attached(&inspected))
}

/// The active selected node, when it has a 2D or 3D place in the world.
pub(crate) fn selected() -> Result<Option<Selected>, EditorContextError> {
    let Some(node) = active()? else {
        return Ok(None);
    };
    let context = EditorContext::current()?;
    let Some(pose) = world_pose(&context, &node)? else {
        return Ok(None);
    };
    Ok(Some(Selected {
        attached: inspected(&node)?,
        node,
        pose,
    }))
}

/// Every node of the open world, each parent before its children.
pub(crate) fn world() -> Result<Vec<WorldNode>, EditorContextError> {
    let context = EditorContext::current()?;
    let roots = context.invoke(EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, json!({}))?;
    let mut nodes = Vec::new();
    gather(&context, &roots, &mut nodes)?;
    Ok(nodes)
}

fn gather(context: &EditorContext, listed: &Value, nodes: &mut Vec<WorldNode>) -> Result<(), EditorContextError> {
    for info in listed.as_array().into_iter().flatten() {
        let Some(node) = info["node"].as_str() else {
            continue;
        };
        nodes.push(WorldNode {
            node: node.to_owned(),
            name: info["name"].as_str().unwrap_or_default().to_owned(),
            attached: inspected(node)?,
        });
        let children = context.invoke(EDITOR_SESSION_WORLD_NODES_GET_CHILDREN, json!({ "node": node }))?;
        gather(context, &children, nodes)?;
    }
    Ok(())
}

/// The 2D or 3D world pose of `node`.
pub(crate) fn world_pose_of(node: &str) -> Result<Option<WorldPose>, EditorContextError> {
    world_pose(&EditorContext::current()?, node)
}

fn world_pose(context: &EditorContext, node: &str) -> Result<Option<WorldPose>, EditorContextError> {
    if let Some(p3) = pose(context, node)? {
        return Ok(Some(WorldPose::ThreeD(p3)));
    }
    Ok(pose_2d(context, node)?.map(WorldPose::TwoD))
}

/// The world pose of `node`. `None` when it has no 3D transform. An ancestor
/// with none adds nothing, as in the scene view.
fn pose(context: &EditorContext, node: &str) -> Result<Option<Pose>, EditorContextError> {
    pose_chain(
        context,
        node,
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
        Pose::composed,
    )
}

fn pose_2d(context: &EditorContext, node: &str) -> Result<Option<Pose2D>, EditorContextError> {
    pose_chain(
        context,
        node,
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D,
        Pose2D::composed,
    )
}

fn pose_chain<T: serde::de::DeserializeOwned, P>(
    context: &EditorContext,
    node: &str,
    route: &str,
    compose: impl FnOnce(Vec<T>) -> P,
) -> Result<Option<P>, EditorContextError> {
    let read = |node: &str| {
        context
            .invoke(route, json!({ "node": node }))
            .ok()
            .and_then(|value| serde_json::from_value::<T>(value).ok())
    };
    let Some(own) = read(node) else {
        return Ok(None);
    };
    let mut chain = vec![own];
    let mut current = node.to_owned();
    loop {
        let info = context.invoke(EDITOR_SESSION_WORLD_NODES_GET_NODE, json!({ "node": current }))?;
        let Some(parent) = info["parent"].as_str() else {
            return Ok(Some(compose(chain)));
        };
        chain.extend(read(parent));
        current = parent.to_owned();
    }
}

/// The components of an `Inspector.Inspect` answer.
pub(crate) fn attached(inspected: &Value) -> Vec<Attached> {
    let empty = Vec::new();
    inspected["components"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|component| {
            let name = component["schema"]["componentType"]["stableId"].as_str()?;
            let enabled = component["enabled"].as_bool().unwrap_or(true);
            let properties = component["properties"].as_array().unwrap_or(&empty);
            let fields = properties.iter().filter_map(|property| {
                let path = property["schema"]["path"].as_str()?;
                let value = serde_json::from_value::<PropertyValue>(property["value"].clone());
                Some((path.to_owned(), value.ok()?))
            });
            Some(Attached {
                component: name.to_owned(),
                enabled,
                fields: Fields::new(fields),
            })
        })
        .collect()
}

/// Write one field, as one undo step.
pub(crate) fn set_value(node: &str, component: &str, path: &str, value: FieldValue) -> Result<(), EditorContextError> {
    write(node, component, path, PropertyValue::from(value))
}

/// Write one text field, as one undo step.
pub(crate) fn set_text(node: &str, component: &str, path: &str, text: &str) -> Result<(), EditorContextError> {
    write(node, component, path, PropertyValue::string(text))
}

fn write(node: &str, component: &str, path: &str, value: PropertyValue) -> Result<(), EditorContextError> {
    EditorContext::current()?.invoke(
        EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({"node": node, "componentType": component, "path": path, "value": value}),
    )?;
    Ok(())
}
