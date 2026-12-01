//! The scene view's tool for spatial audio. It draws whatever the active node
//! holds and turns a drag on a handle into one write of one field: the value
//! follows the pointer as a preview and is written on release, because an
//! undo group cannot span pointer events.

use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::{EditorTool, ToolDrawContext, ToolPointerEvent, ToolPointerPhase, ToolResponse, editor_tool};
use glam::Vec3;

use super::{
    geometry::{Color, Ray, Segment, cross},
    gizmo::{self, Gizmo},
    handle::{FieldValue, Handle, pick},
    paths,
    scene::{self, Selected},
    source,
};

acacia_editor_rs::package_asset!("spatial/gizmo.png");

const HANDLE_COLOR: Color = [1.0, 1.0, 1.0, 1.0];

/// The handle being dragged and the value it has reached.
struct Grab {
    node: String,
    handle: Handle,
    value: Option<FieldValue>,
}

#[derive(Default)]
struct SpatialTool {
    grab: Option<Grab>,
    eye: Option<Vec3>,
}

impl SpatialTool {
    /// The gizmos of `selected`, showing the drag in progress.
    fn gizmos(&self, selected: &Selected) -> Vec<Gizmo> {
        selected
            .attached
            .iter()
            .filter_map(|attached| {
                let previewed = self.grab.as_ref().and_then(|grab| {
                    let value = grab.value?;
                    (grab.node == selected.node && grab.handle.component == attached.component)
                        .then(|| attached.fields.clone().with(&grab.handle.path, value))
                });
                let fields = previewed.as_ref().unwrap_or(&attached.fields);
                gizmo::of(&attached.component, fields, selected.pose)
            })
            .collect()
    }

    fn take_handle(&mut self, ray: Ray) -> Result<ToolResponse, String> {
        let Some(selected) = scene::selected()? else {
            return Ok(ToolResponse::Ignored);
        };
        let handles: Vec<Handle> = self
            .gizmos(&selected)
            .into_iter()
            .flat_map(|gizmo| gizmo.handles)
            .collect();
        let Some(handle) = pick(&handles, ray) else {
            return Ok(ToolResponse::Ignored);
        };
        self.grab = Some(Grab {
            node: selected.node,
            handle: handle.clone(),
            value: None,
        });
        Ok(ToolResponse::Captured)
    }
}

#[editor_tool(
    "acacia-audio.spatial",
    name = "Spatial Audio",
    icon = "package://acacia-audio/spatial/gizmo.png",
    dimensions = ["3d"]
)]
impl EditorTool for SpatialTool {
    fn on_pointer(&mut self, event: &ToolPointerEvent) -> Result<ToolResponse, String> {
        let Some(ray) = Ray::new(event.ray_origin, event.ray_direction) else {
            return Ok(ToolResponse::Ignored);
        };
        self.eye = Some(ray.origin());
        match event.phase {
            ToolPointerPhase::Move => Ok(ToolResponse::Ignored),
            ToolPointerPhase::Down => self.take_handle(ray),
            ToolPointerPhase::Drag => {
                let Some(grab) = &mut self.grab else {
                    return Ok(ToolResponse::Ignored);
                };
                grab.value = grab.handle.value(ray).or(grab.value);
                Ok(ToolResponse::Handled)
            }
            ToolPointerPhase::Up => {
                let Some(grab) = self.grab.take() else {
                    return Ok(ToolResponse::Ignored);
                };
                if let Some(value) = grab.value {
                    let handle = &grab.handle;
                    scene::set_value(&grab.node, handle.component, &handle.path, value)?;
                }
                Ok(ToolResponse::Handled)
            }
        }
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), String> {
        let Some(selected) = scene::selected()? else {
            return Ok(());
        };
        let mut handle_segments: Vec<Segment> = Vec::new();
        for gizmo in self.gizmos(&selected) {
            for shape in gizmo.shapes {
                draw_shape(draw, shape)?;
            }
            for handle in gizmo.handles {
                cross(handle.at, self.eye, HANDLE_COLOR, &mut handle_segments);
            }
        }
        let holds_source = |attached: &scene::Attached| attached.component == source::SOURCE;
        if selected.attached.iter().any(holds_source) {
            handle_segments.extend(paths::from_source(selected.pose.position)?);
        }
        for segment in handle_segments {
            draw.line(segment.from.to_array(), segment.to.to_array(), segment.color, true)?;
        }
        Ok(())
    }

    fn on_will_be_deactivated(&mut self) -> Result<(), String> {
        self.grab = None;
        Ok(())
    }
}

fn draw_shape(draw: &mut ToolDrawContext, shape: ToolShape) -> Result<(), String> {
    match shape {
        ToolShape::Line {
            from,
            to,
            color,
            overlay,
        } => draw.line(from, to, color, overlay),
        ToolShape::WireBox {
            center,
            rotation: Some(rotation),
            size,
            color,
            overlay,
        } => draw.oriented_wire_box(center, rotation, size, color, overlay),
        ToolShape::WireBox {
            center,
            rotation: None,
            size,
            color,
            overlay,
        } => draw.wire_box(center, size, color, overlay),
        ToolShape::WireSphere {
            center,
            rotation,
            radius,
            color,
            overlay,
        } => draw.wire_sphere(center, rotation, radius, color, overlay),
        ToolShape::WireDisc {
            center,
            normal,
            radius,
            color,
            overlay,
        } => draw.wire_disc(center, normal, radius, color, overlay),
        _ => Ok(()),
    }
}
