//! Edit-mode gizmo drawers: the `[DrawGizmo]` and `#[draw_gizmo]` methods
//! editor code declares for a script type. Each rendered scene view frame runs
//! one batch per script type: every drawer of that type, in declaration order,
//! over the nodes that carry the script in the states the drawer names. A
//! target is a read-only view of the node's authored values; edit mode has no
//! live script instance.

use std::collections::HashSet;

use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult, GizmoBatchTarget, GizmoRun, GizmoShape};
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::managed_editor::ExtensionProvider;
use crate::viewport_contract::{GizmoLine, GizmoPoint};
use crate::world_view::geometry;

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
    palette: ViewportPalette,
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
            palette: ViewportPalette::from_theme(),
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
                        match shape.validate() {
                            Ok(()) => push_shape(&mut frame, shape, &self.palette),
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
    let targets: Vec<GizmoBatchTarget> = published
        .nodes
        .iter()
        .filter(|node| active_in_hierarchy(published, node))
        .filter_map(|node| {
            let fields = node.scripts.get(component)?;
            let (scale, rotation, position) = world_matrix(published, node).to_scale_rotation_translation();
            Some(GizmoBatchTarget {
                node: node.id.clone(),
                selected: published.selected_node_ids.contains(&node.id) || published.selected_node_id == node.id,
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

fn push_shape(frame: &mut GizmoFrame, shape: &GizmoShape, palette: &ViewportPalette) {
    let lines = &mut frame.lines;
    match shape {
        &GizmoShape::Line { from, to, color } => {
            segments(lines, rgba(color))(Vec3::from_array(from), Vec3::from_array(to))
        }
        &GizmoShape::WireCube { center, size, color } => geometry::wire_box(
            Vec3::from_array(center),
            Quat::IDENTITY,
            Vec3::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::WireBox {
            center,
            rotation,
            size,
            color,
        }
        | &GizmoShape::Box {
            center,
            rotation,
            size,
            color,
        } => geometry::wire_box(
            Vec3::from_array(center),
            normalize_quat(rotation),
            Vec3::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::WireSphere { center, radius, color } | &GizmoShape::Sphere { center, radius, color } => {
            geometry::wire_sphere(Vec3::from_array(center), radius, &mut segments(lines, rgba(color)))
        }
        &GizmoShape::WireDisc {
            center,
            normal,
            radius,
            color,
        } => geometry::wire_disc(
            Vec3::from_array(center),
            Vec3::from_array(normal),
            radius,
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::WireRect {
            center,
            rotation,
            size,
            color,
        } => geometry::wire_rect(
            Vec3::from_array(center),
            normalize_quat(rotation),
            Vec2::from_array(size),
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::Point { position, color } => frame.points.push(GizmoPoint {
            position,
            rgba: rgba(color),
        }),
        &GizmoShape::Arrow {
            from,
            to,
            head_size,
            color,
        } => push_arrow(
            Vec3::from_array(from),
            Vec3::from_array(to),
            head_size,
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::Arc {
            center,
            normal,
            from_dir,
            radius,
            angle,
            color,
        } => push_arc(
            Vec3::from_array(center),
            Vec3::from_array(normal),
            Vec3::from_array(from_dir),
            radius,
            angle,
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::Capsule {
            center,
            rotation,
            radius,
            height,
            color,
        } => push_capsule(
            Vec3::from_array(center),
            normalize_quat(rotation),
            radius,
            height,
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::Cylinder {
            center,
            rotation,
            radius,
            height,
            color,
        } => push_cylinder(
            Vec3::from_array(center),
            normalize_quat(rotation),
            radius,
            height,
            &mut segments(lines, rgba(color)),
        ),
        &GizmoShape::Cone {
            tip,
            direction,
            radius,
            height,
            color,
        } => push_cone(
            Vec3::from_array(tip),
            Vec3::from_array(direction),
            radius,
            height,
            &mut segments(lines, rgba(color)),
        ),
        GizmoShape::Polyline { points, closed, color } => {
            let mut emit = segments(lines, rgba(*color));
            for pair in points.windows(2) {
                emit(Vec3::from_array(pair[0]), Vec3::from_array(pair[1]));
            }
            if *closed && points.len() >= 2 {
                emit(Vec3::from_array(points[points.len() - 1]), Vec3::from_array(points[0]));
            }
        }
        &GizmoShape::Cross { center, length, color } => {
            let c = Vec3::from_array(center);
            let h = length * 0.5;
            let mut emit = segments(lines, rgba(color));
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                emit(c - axis * h, c + axis * h);
            }
        }
        &GizmoShape::Axes {
            origin,
            rotation,
            length,
        } => {
            let o = Vec3::from_array(origin);
            let r = normalize_quat(rotation);
            for (axis, color) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().zip(palette.axes()) {
                segments(lines, rgba_u8(color))(o, o + r * (axis * length));
            }
        }
        GizmoShape::Marker { position, color, .. } => frame.points.push(GizmoPoint {
            position: *position,
            rgba: rgba(*color),
        }),
        GizmoShape::Label { .. } => {}
    }
}

fn normalize_quat(rotation: [f32; 4]) -> Quat {
    let q = Quat::from_array(rotation);
    if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn push_arrow(from: Vec3, to: Vec3, head_size: f32, emit: &mut impl FnMut(Vec3, Vec3)) {
    emit(from, to);
    let Some(dir) = (to - from).try_normalize() else {
        return;
    };
    let head = head_size.max(0.0);
    if head <= f32::EPSILON {
        return;
    }
    let (u, v) = dir.any_orthonormal_pair();
    let back = to - dir * head;
    let wing = head * 0.4;
    for offset in [u * wing, -u * wing, v * wing, -v * wing] {
        emit(to, back + offset);
    }
}

fn push_arc(center: Vec3, normal: Vec3, from_dir: Vec3, radius: f32, angle: f32, emit: &mut impl FnMut(Vec3, Vec3)) {
    let Some(n) = normal.try_normalize() else {
        return;
    };
    let Some(u) = (from_dir - n * from_dir.dot(n)).try_normalize() else {
        return;
    };
    let v = n.cross(u);
    let steps = geometry::CIRCLE_SEGMENTS;
    let mut prev = center + u * radius;
    for i in 1..=steps {
        let a = angle * (i as f32 / steps as f32);
        let next = center + (u * a.cos() + v * a.sin()) * radius;
        emit(prev, next);
        prev = next;
    }
}

fn push_cylinder(center: Vec3, rotation: Quat, radius: f32, height: f32, emit: &mut impl FnMut(Vec3, Vec3)) {
    let up = rotation * Vec3::Y;
    let half_h = (height * 0.5).max(0.0);
    let top = center + up * half_h;
    let bottom = center - up * half_h;
    geometry::wire_disc(top, up, radius, emit);
    geometry::wire_disc(bottom, up, radius, emit);
    for local in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let offset = (rotation * local) * radius;
        emit(bottom + offset, top + offset);
    }
}

fn push_capsule(center: Vec3, rotation: Quat, radius: f32, height: f32, emit: &mut impl FnMut(Vec3, Vec3)) {
    let up = rotation * Vec3::Y;
    let right = rotation * Vec3::X;
    let forward = rotation * Vec3::Z;
    let half_cyl = (height * 0.5 - radius).max(0.0);
    let top = center + up * half_cyl;
    let bottom = center - up * half_cyl;
    geometry::wire_disc(top, up, radius, emit);
    geometry::wire_disc(bottom, up, radius, emit);
    for offset in [right * radius, -right * radius, forward * radius, -forward * radius] {
        emit(bottom + offset, top + offset);
    }
    let pi = core::f32::consts::PI;
    push_arc(top, forward, right, radius, pi, emit);
    push_arc(top, right, forward, radius, -pi, emit);
    push_arc(bottom, forward, -right, radius, pi, emit);
    push_arc(bottom, right, -forward, radius, -pi, emit);
}

fn push_cone(tip: Vec3, direction: Vec3, radius: f32, height: f32, emit: &mut impl FnMut(Vec3, Vec3)) {
    let Some(dir) = direction.try_normalize() else {
        return;
    };
    let base = tip + dir * height.max(0.0);
    geometry::wire_disc(base, dir, radius, emit);
    let (u, v) = dir.any_orthonormal_pair();
    for offset in [u * radius, -u * radius, v * radius, -v * radius] {
        emit(tip, base + offset);
    }
}

#[cfg(test)]
#[path = "../tests/gizmo_shapes.rs"]
mod shape_tests;
