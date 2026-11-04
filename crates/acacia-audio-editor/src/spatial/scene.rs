//! What the tool reads from and writes to the open world, through the routes
//! the Inspector uses.

use acacia_editor_protocol::routes::api::{
    INSPECTION_INSPECTOR_INSPECT, INSPECTION_INSPECTOR_SET_VALUE, WORLD_SELECTION_ACTIVE,
    WORLD_WORLD_NODES_GET_CHILDREN, WORLD_WORLD_NODES_GET_NODE, WORLD_WORLD_NODES_GET_ROOT_NODES,
    WORLD_WORLD_NODES_GET_TRANSFORM3_D,
};
use acacia_editor_rs::{EditorContext, PropertyValue};
use serde_json::{Value, json};

use super::{
    fields::Fields,
    geometry::{LocalTransform, Pose},
    handle::FieldValue,
};

/// One component a node holds and its values.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Attached {
    pub(crate) component: String,
    pub(crate) fields: Fields,
}

/// The node the tool works on, where it is and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Selected {
    pub(crate) node: String,
    pub(crate) pose: Pose,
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
pub(crate) fn active() -> Result<Option<String>, String> {
    let active = EditorContext::current()?.invoke(WORLD_SELECTION_ACTIVE, json!({}))?;
    Ok(active.as_str().map(str::to_owned))
}

/// The components `node` holds.
pub(crate) fn inspected(node: &str) -> Result<Vec<Attached>, String> {
    let inspected =
        EditorContext::current()?.invoke(INSPECTION_INSPECTOR_INSPECT, json!({ "node": node }))?;
    Ok(attached(&inspected))
}

/// The active selected node, when it has a place in the 3D world.
pub(crate) fn selected() -> Result<Option<Selected>, String> {
    let Some(node) = active()? else {
        return Ok(None);
    };
    let Some(pose) = pose(&EditorContext::current()?, &node)? else {
        return Ok(None);
    };
    Ok(Some(Selected {
        attached: inspected(&node)?,
        node,
        pose,
    }))
}

/// Every node of the open world, each parent before its children.
pub(crate) fn world() -> Result<Vec<WorldNode>, String> {
    let context = EditorContext::current()?;
    let roots = context.invoke(WORLD_WORLD_NODES_GET_ROOT_NODES, json!({}))?;
    let mut nodes = Vec::new();
    gather(&context, &roots, &mut nodes)?;
    Ok(nodes)
}

fn gather(
    context: &EditorContext,
    listed: &Value,
    nodes: &mut Vec<WorldNode>,
) -> Result<(), String> {
    for info in listed.as_array().into_iter().flatten() {
        let Some(node) = info["node"].as_str() else {
            continue;
        };
        nodes.push(WorldNode {
            node: node.to_owned(),
            name: info["name"].as_str().unwrap_or_default().to_owned(),
            attached: inspected(node)?,
        });
        let children = context.invoke(WORLD_WORLD_NODES_GET_CHILDREN, json!({ "node": node }))?;
        gather(context, &children, nodes)?;
    }
    Ok(())
}

/// The world pose of `node`. `None` when it has no 3D transform.
pub(crate) fn pose_of(node: &str) -> Result<Option<Pose>, String> {
    pose(&EditorContext::current()?, node)
}

/// The world pose of `node`. `None` when it has no 3D transform. An ancestor
/// with none adds nothing, as in the scene view.
fn pose(context: &EditorContext, node: &str) -> Result<Option<Pose>, String> {
    let read = |node: &str| {
        context
            .invoke(WORLD_WORLD_NODES_GET_TRANSFORM3_D, json!({ "node": node }))
            .ok()
            .and_then(|value| serde_json::from_value::<LocalTransform>(value).ok())
    };
    let Some(own) = read(node) else {
        return Ok(None);
    };
    let mut chain = vec![own];
    let mut current = node.to_owned();
    loop {
        let info = context.invoke(WORLD_WORLD_NODES_GET_NODE, json!({ "node": current }))?;
        let Some(parent) = info["parent"].as_str() else {
            return Ok(Some(Pose::composed(chain)));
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
            let properties = component["properties"].as_array().unwrap_or(&empty);
            let fields = properties.iter().filter_map(|property| {
                let path = property["schema"]["path"].as_str()?;
                let value = serde_json::from_value::<PropertyValue>(property["value"].clone());
                Some((path.to_owned(), value.ok()?))
            });
            Some(Attached {
                component: name.to_owned(),
                fields: Fields::new(fields),
            })
        })
        .collect()
}

/// Write one field, as one undo step.
pub(crate) fn set_value(
    node: &str,
    component: &str,
    path: &str,
    value: FieldValue,
) -> Result<(), String> {
    write(node, component, path, PropertyValue::from(value))
}

/// Write one text field, as one undo step.
pub(crate) fn set_text(node: &str, component: &str, path: &str, text: &str) -> Result<(), String> {
    let value = PropertyValue::String {
        value: text.to_owned(),
    };
    write(node, component, path, value)
}

fn write(node: &str, component: &str, path: &str, value: PropertyValue) -> Result<(), String> {
    EditorContext::current()?.invoke(
        INSPECTION_INSPECTOR_SET_VALUE,
        json!({"node": node, "componentType": component, "path": path, "value": value}),
    )?;
    Ok(())
}
