//! Edit-mode gizmo drawers: the `[DrawGizmo]` and `#[draw_gizmo]` methods
//! editor code declares for a script type. Each rendered scene view frame runs
//! one batch per script type: every drawer of that type, in declaration order,
//! over the nodes that carry the script in the states the drawer names. A
//! target is a read-only view of the node's authored values; edit mode has no
//! live script instance.

use std::collections::HashSet;

use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::gizmo_geometry;
use crate::managed_editor::ExtensionProvider;
use crate::viewport_contract::{GizmoLine, GizmoPoint};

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

/// A shape in world space; `color` is straight RGBA in 0..1 and `rotation`
/// a quaternion as x, y, z, w.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GizmoShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
    },
    /// An axis-aligned box.
    WireCube {
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
    },
    /// A box turned by `rotation`.
    WireBox {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: [f32; 4],
    },
    WireSphere {
        center: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
    /// A circle in the plane facing `normal`.
    WireDisc {
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: [f32; 4],
    },
    /// A rectangle in the local XY plane of `rotation`, facing its +Z.
    WireRect {
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 2],
        color: [f32; 4],
    },
    /// A marker of fixed screen size at `position`.
    Point { position: [f32; 3], color: [f32; 4] },
}

/// Runs a batch's drawers in the code that declared them.
pub trait GizmoDrawing {
    fn draw(
        &mut self,
        provider: ExtensionProvider,
        batch: &GizmoBatch,
    ) -> Result<GizmoBatchResult, String>;
}

/// One rendered frame's gizmos: the segments and points to draw and the
/// errors not reported before.
#[derive(Debug, Default, PartialEq)]
pub struct GizmoFrame {
    pub lines: Vec<GizmoLine>,
    pub points: Vec<GizmoPoint>,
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
        let mut components: Vec<(String, ExtensionProvider, Vec<GizmoDrawerDeclaration>)> =
            Vec::new();
        for (index, drawer) in drawers.iter().enumerate() {
            let provider = providers[index];
            match components.iter_mut().find(|(component, source, _)| {
                *component == drawer.component && *source == provider
            }) {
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
                    for shape in &result.shapes {
                        push_shape(&mut frame, shape);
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

/// Collects `rgba` segments into `lines`.
fn segments(lines: &mut Vec<GizmoLine>, rgba: [u8; 4]) -> impl FnMut(Vec3, Vec3) + '_ {
    move |from, to| {
        lines.push(GizmoLine {
            from: from.to_array(),
            to: to.to_array(),
            rgba,
        })
    }
}

fn push_shape(frame: &mut GizmoFrame, shape: &GizmoShape) {
    let lines = &mut frame.lines;
    match *shape {
        GizmoShape::Line { from, to, color } => {
            segments(lines, rgba(color))(Vec3::from_array(from), Vec3::from_array(to))
        }
        GizmoShape::WireCube {
            center,
            size,
            color,
        } => gizmo_geometry::wire_box(
            Vec3::from_array(center),
            Quat::IDENTITY,
            Vec3::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::WireBox {
            center,
            rotation,
            size,
            color,
        } => gizmo_geometry::wire_box(
            Vec3::from_array(center),
            Quat::from_array(rotation).normalize(),
            Vec3::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::WireSphere {
            center,
            radius,
            color,
        } => gizmo_geometry::wire_sphere(
            Vec3::from_array(center),
            radius,
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::WireDisc {
            center,
            normal,
            radius,
            color,
        } => gizmo_geometry::wire_disc(
            Vec3::from_array(center),
            Vec3::from_array(normal),
            radius,
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::WireRect {
            center,
            rotation,
            size,
            color,
        } => gizmo_geometry::wire_rect(
            Vec3::from_array(center),
            Quat::from_array(rotation).normalize(),
            Vec2::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::Point { position, color } => frame.points.push(GizmoPoint {
            position,
            rgba: rgba(color),
        }),
    }
}

#[cfg(test)]
#[path = "../tests/gizmo_shapes.rs"]
mod shape_tests;
