//! Edit-mode gizmo drawers: the `[DrawGizmo]` and `#[draw_gizmo]` methods
//! editor code declares for a component or script type. Each rendered scene
//! view frame runs one batch per component type: every drawer of that type, in
//! declaration order, over the nodes that carry the component or script in the
//! states the drawer names. A target is a read-only view of the node's
//! authored values; edit mode has no live script instance.

use std::collections::HashSet;

use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult, GizmoBatchTarget, GizmoRun, GizmoShape};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;
use glam::{Mat4, Quat, Vec3};

use crate::managed_editor::ExtensionProvider;

#[derive(Debug, thiserror::Error)]
pub enum GizmoDrawError {
    #[error(transparent)]
    ManagedEditorInvoke(#[from] crate::managed_editor::ManagedEditorInvokeError),

    #[error("No executable Rust editor code draws these gizmos")]
    NoRustProvider,

    #[error(transparent)]
    RustEditorCall(#[from] crate::managed_editor::RustEditorCallError),

    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// Runs a batch's drawers in the code that declared them.
pub trait GizmoDrawing {
    fn draw(&mut self, provider: ExtensionProvider, batch: &GizmoBatch) -> Result<GizmoBatchResult, GizmoDrawError>;
}

/// One rendered frame's gizmos: validated shapes for the World View to draw
/// and the errors not reported before.
#[derive(Debug, Default, PartialEq)]
pub struct GizmoFrame {
    pub shapes: Vec<GizmoShape>,
    pub errors: Vec<String>,
}

/// The loaded session's gizmo drawers, grouped by script type in declaration
/// order, and the code that runs them.
pub struct ExtensionGizmos {
    components: Vec<(String, ExtensionProvider, Vec<GizmoDrawerDeclaration>)>,
    drawing: Box<dyn GizmoDrawing>,
    reported: HashSet<String>,
}

impl ExtensionGizmos {
    /// `providers` names the provider of each drawer in `drawers`. `None`
    /// when no drawer is declared.
    pub fn new(
        drawers: &[GizmoDrawerDeclaration],
        providers: &[ExtensionProvider],
        drawing: Box<dyn GizmoDrawing>,
    ) -> Option<Self> {
        if drawers.is_empty() {
            return None;
        }
        assert_eq!(
            drawers.len(),
            providers.len(),
            "Every gizmo drawer must have a provider"
        );
        let mut components: Vec<(String, ExtensionProvider, Vec<GizmoDrawerDeclaration>)> = Vec::new();
        for (index, drawer) in drawers.iter().enumerate() {
            let provider = providers[index];
            match components
                .iter_mut()
                .find(|(component, source, _)| *component == drawer.component && *source == provider)
            {
                Some((_, _, list)) => list.push(drawer.clone()),
                None => components.push((drawer.component.clone(), provider, vec![drawer.clone()])),
            }
        }
        Some(Self {
            components,
            drawing,
            reported: HashSet::new(),
        })
    }

    /// Run every drawer over the authored world `published` shows. An error
    /// is returned once, the first frame it occurs.
    pub fn draw(&mut self, published: &EditorPanelSnapshot) -> GizmoFrame {
        let mut frame = GizmoFrame::default();
        for (component, provider, drawers) in &self.components {
            let Some(batch) = batch(published, component, drawers) else {
                continue;
            };
            match self.drawing.draw(*provider, &batch) {
                Ok(result) => {
                    for shape in result.shapes {
                        match shape.validate() {
                            Ok(()) => frame.shapes.push(shape),
                            Err(error) => frame
                                .errors
                                .push(format!("Invalid gizmo shape from '{component}': {error}")),
                        }
                    }
                    frame.errors.extend(result.errors);
                }
                Err(error) => frame
                    .errors
                    .push(format!("Gizmo drawers for '{component}' could not run: {error}")),
            }
        }
        frame.errors.retain(|error| self.reported.insert(error.clone()));
        frame
    }
}

/// The batch for `component`'s drawers over the active nodes that carry it,
/// in hierarchy order; `None` when no drawer has a node to draw for.
fn batch(published: &EditorPanelSnapshot, component: &str, drawers: &[GizmoDrawerDeclaration]) -> Option<GizmoBatch> {
    let lookup = published.component_values_lookup(component);
    let targets: Vec<GizmoBatchTarget> = published
        .nodes
        .iter()
        .filter(|node| active_in_hierarchy(published, node))
        .filter_map(|node| {
            let fields = lookup.values_for(node)?;
            let (scale, rotation, position) = world_matrix(published, node).to_scale_rotation_translation();
            Some(GizmoBatchTarget {
                node: node.id.clone(),
                selected: published.selected_node_ids.contains(&node.id) || published.selected_node_id == node.id,
                position: position.to_array(),
                rotation: rotation.to_array(),
                scale: scale.to_array(),
                fields: json_of(&acacia_binary::Value::Table(fields)),
            })
        })
        .collect();
    let runs: Vec<GizmoRun> = drawers
        .iter()
        .filter_map(|drawer| {
            let indices: Vec<usize> = targets
                .iter()
                .enumerate()
                .filter(|(_, target)| {
                    if target.selected {
                        drawer.selected
                    } else {
                        drawer.not_selected
                    }
                })
                .map(|(index, _)| index)
                .collect();
            (!indices.is_empty()).then(|| GizmoRun {
                type_name: drawer.type_name.clone(),
                method: drawer.method.clone(),
                targets: indices,
            })
        })
        .collect();
    (!runs.is_empty()).then(|| GizmoBatch {
        component: component.to_owned(),
        targets,
        runs,
    })
}

fn parent<'a>(published: &'a EditorPanelSnapshot, node: &Node) -> Option<&'a Node> {
    let id = node.parent_id.as_deref()?;
    published
        .nodes
        .iter()
        .find(|candidate| candidate.id == id)
        .map(|candidate| &**candidate)
}

fn active_in_hierarchy(published: &EditorPanelSnapshot, node: &Node) -> bool {
    let mut current = Some(node);
    let mut depth = 0;
    while let Some(node) = current {
        if !node.active {
            return false;
        }
        depth += 1;
        if depth > published.nodes.len() {
            return true;
        }
        current = parent(published, node);
    }
    true
}

/// The node's authored transform composed through its parents; a node with
/// no transform adds none.
fn world_matrix(published: &EditorPanelSnapshot, node: &Node) -> Mat4 {
    std::iter::successors(Some(node), |node| parent(published, node))
        .take(published.nodes.len())
        .filter_map(Node::transform_3d_shape)
        .fold(Mat4::IDENTITY, |matrix, (position, rotation, scale)| {
            Mat4::from_scale_rotation_translation(
                Vec3::from_array(scale),
                Quat::from_array(rotation).normalize(),
                Vec3::from_array(position),
            ) * matrix
        })
}

fn json_of(value: &acacia_binary::Value) -> serde_json::Value {
    use acacia_binary::Value;
    match value {
        Value::String(text) | Value::Datetime(text) => serde_json::Value::String(text.clone()),
        Value::Integer(number) => serde_json::Value::from(*number),
        Value::Float(number) => {
            serde_json::Number::from_f64(*number).map_or(serde_json::Value::Null, serde_json::Value::Number)
        }
        Value::Boolean(flag) => serde_json::Value::Bool(*flag),
        Value::Array(values) => serde_json::Value::Array(values.iter().map(json_of).collect()),
        Value::Table(table) => {
            serde_json::Value::Object(table.iter().map(|(key, value)| (key.clone(), json_of(value))).collect())
        }
    }
}
