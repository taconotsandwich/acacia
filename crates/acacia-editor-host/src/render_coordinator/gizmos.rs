//! Edit-mode gizmo drawers: the `[DrawGizmo]` and `#[draw_gizmo]` methods
//! editor code declares for a script type. Each rendered scene view frame runs
//! one batch per script type: every drawer of that type, in declaration order,
//! over the nodes that carry the script in the states the drawer names. A
//! target is a read-only view of the node's authored values; edit mode has no
//! live script instance.

use std::collections::HashSet;

use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::managed_editor::ExtensionProvider;
use crate::viewport_contract::GizmoLine;

/// Segments drawn for each circle of a wire sphere.
const SPHERE_SEGMENTS: usize = 32;

/// The drawers of one script type and the nodes they draw for.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoBatch {
    pub component: String,
    pub targets: Vec<GizmoBatchTarget>,
    pub runs: Vec<GizmoRun>,
}

/// One node carrying the batch's script: its world transform and the
/// script's authored fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoBatchTarget {
    pub node: String,
    pub selected: bool,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub fields: serde_json::Value,
}

/// One drawer and the batch targets it runs for, by index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoRun {
    pub type_name: String,
    pub method: String,
    pub targets: Vec<usize>,
}

/// What a batch's drawers drew, and why any of them failed.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct GizmoBatchResult {
    #[serde(default)]
    pub shapes: Vec<GizmoShape>,
    #[serde(default)]
    pub errors: Vec<String>,
}

/// A shape in world space; `color` is straight RGBA in 0..1.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GizmoShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
    },
    WireCube {
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
    },
    WireSphere {
        center: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
}

/// Runs a batch's drawers in the code that declared them.
pub trait GizmoDrawing {
    fn draw(&mut self, batch: &GizmoBatch) -> Result<GizmoBatchResult, String>;
}

/// One rendered frame's gizmos: the segments to draw and the errors not
/// reported before.
#[derive(Debug, Default, PartialEq)]
pub struct GizmoFrame {
    pub lines: Vec<GizmoLine>,
    pub errors: Vec<String>,
}

/// The loaded session's gizmo drawers, grouped by script type in declaration
/// order, and the code that runs them.
pub struct ExtensionGizmos {
    components: Vec<(String, Vec<GizmoDrawerDeclaration>)>,
    unsupported: Vec<GizmoDrawerDeclaration>,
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
        let mut components: Vec<(String, Vec<GizmoDrawerDeclaration>)> = Vec::new();
        let mut unsupported = Vec::new();
        for (index, drawer) in drawers.iter().enumerate() {
            // Rust drawers are declared but have no executable host yet.
            if providers.get(index) != Some(&ExtensionProvider::CoreClr) {
                unsupported.push(drawer.clone());
                continue;
            }
            match components
                .iter_mut()
                .find(|(component, _)| *component == drawer.component)
            {
                Some((_, list)) => list.push(drawer.clone()),
                None => components.push((drawer.component.clone(), vec![drawer.clone()])),
            }
        }
        Some(Self {
            components,
            unsupported,
            drawing,
            reported: HashSet::new(),
        })
    }

    /// Run every drawer over the authored world `published` shows. An error
    /// is returned once, the first frame it occurs.
    pub fn draw(&mut self, published: &EditorPanelSnapshot) -> GizmoFrame {
        let mut frame = GizmoFrame::default();
        for drawer in &self.unsupported {
            frame.errors.push(format!(
                "Gizmo drawer '{}.{}' has Rust metadata but no executable Rust gizmo drawer.",
                drawer.type_name, drawer.method
            ));
        }
        for (component, drawers) in &self.components {
            let Some(batch) = batch(published, component, drawers) else {
                continue;
            };
            match self.drawing.draw(&batch) {
                Ok(result) => {
                    for shape in &result.shapes {
                        push_segments(&mut frame.lines, shape);
                    }
                    frame.errors.extend(result.errors);
                }
                Err(error) => frame.errors.push(format!(
                    "Gizmo drawers for '{component}' could not run: {error}"
                )),
            }
        }
        frame
            .errors
            .retain(|error| self.reported.insert(error.clone()));
        frame
    }
}

/// The batch for `component`'s drawers over the active nodes that carry it,
/// in hierarchy order; `None` when no drawer has a node to draw for.
fn batch(
    published: &EditorPanelSnapshot,
    component: &str,
    drawers: &[GizmoDrawerDeclaration],
) -> Option<GizmoBatch> {
    let targets: Vec<GizmoBatchTarget> = published
        .nodes
        .iter()
        .filter(|node| active_in_hierarchy(published, node))
        .filter_map(|node| {
            let fields = node.scripts.get(component)?;
            let (scale, rotation, position) =
                world_matrix(published, node).to_scale_rotation_translation();
            Some(GizmoBatchTarget {
                node: node.id.clone(),
                selected: published.selected_node_ids.contains(&node.id)
                    || published.selected_node_id == node.id,
                position: position.to_array(),
                rotation: rotation.to_array(),
                scale: scale.to_array(),
                fields: json_of(fields),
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
    published.nodes.iter().find(|candidate| candidate.id == id)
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
    let mut matrix = Mat4::IDENTITY;
    let mut current = Some(node);
    let mut depth = 0;
    while let Some(node) = current {
        if let Some((position, rotation, scale)) = node.transform_3d_shape() {
            matrix = Mat4::from_scale_rotation_translation(
                Vec3::from_array(scale),
                Quat::from_array(rotation).normalize(),
                Vec3::from_array(position),
            ) * matrix;
        }
        depth += 1;
        if depth > published.nodes.len() {
            break;
        }
        current = parent(published, node);
    }
    matrix
}

fn json_of(value: &acacia_binary::Value) -> serde_json::Value {
    use acacia_binary::Value;
    match value {
        Value::String(text) | Value::Datetime(text) => serde_json::Value::String(text.clone()),
        Value::Integer(number) => serde_json::Value::from(*number),
        Value::Float(number) => serde_json::Number::from_f64(*number)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::Boolean(flag) => serde_json::Value::Bool(*flag),
        Value::Array(values) => serde_json::Value::Array(values.iter().map(json_of).collect()),
        Value::Table(table) => serde_json::Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), json_of(value)))
                .collect(),
        ),
    }
}

fn rgba(color: [f32; 4]) -> [u8; 4] {
    color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn push_segments(lines: &mut Vec<GizmoLine>, shape: &GizmoShape) {
    match *shape {
        GizmoShape::Line { from, to, color } => lines.push(GizmoLine {
            from,
            to,
            rgba: rgba(color),
        }),
        GizmoShape::WireCube {
            center,
            size,
            color,
        } => {
            let center = Vec3::from_array(center);
            let half = Vec3::from_array(size) * 0.5;
            let corner = |index: usize| {
                center
                    + half
                        * Vec3::new(
                            if index & 1 == 0 { -1.0 } else { 1.0 },
                            if index & 2 == 0 { -1.0 } else { 1.0 },
                            if index & 4 == 0 { -1.0 } else { 1.0 },
                        )
            };
            // Each corner joins the corners that differ from it in one axis.
            for from in 0..8 {
                for axis in [1, 2, 4] {
                    if from & axis == 0 {
                        lines.push(GizmoLine {
                            from: corner(from).to_array(),
                            to: corner(from | axis).to_array(),
                            rgba: rgba(color),
                        });
                    }
                }
            }
        }
        GizmoShape::WireSphere {
            center,
            radius,
            color,
        } => {
            let center = Vec3::from_array(center);
            for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
                let point = |step: usize| {
                    let angle = step as f32 / SPHERE_SEGMENTS as f32 * std::f32::consts::TAU;
                    center + (u * angle.cos() + v * angle.sin()) * radius
                };
                for step in 0..SPHERE_SEGMENTS {
                    lines.push(GizmoLine {
                        from: point(step).to_array(),
                        to: point(step + 1).to_array(),
                        rgba: rgba(color),
                    });
                }
            }
        }
    }
}
