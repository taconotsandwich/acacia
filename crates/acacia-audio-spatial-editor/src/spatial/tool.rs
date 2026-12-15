//! The scene view's tool for spatial audio. It draws the active node's
//! handles, listener axes, rooms, portals, emitters and acoustic paths, and
//! turns a drag on a handle into one write of one field: the handle follows
//! the pointer as a preview and the value is written on release, because an
//! undo group cannot span pointer events. A source's ranges are the World
//! View guide's (`super::world_view`), drawn whatever tool is active.

use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::{
    EditorContextError, EditorTool, ToolDrawContext, ToolDrawError, ToolPointerEvent, ToolPointerPhase, ToolResponse,
    editor_tool,
};
use glam::Vec3;

use super::{
    fields::Fields,
    geometry::{Color, Ray, Segment, cross},
    gizmo::{self, Gizmo},
    handle::{FieldValue, Handle, pick},
    paths,
    scene::{self, Selected},
    source,
};

acacia_editor_rs::package_asset!("spatial/gizmo.png");

/// The theme's text color.
const HANDLE_COLOR: Color = super::geometry::srgb(0xec, 0xec, 0xf2, 1.0);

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
    fn previewed(&self, node: &str, component: &str, fields: &Fields) -> Option<Fields> {
        let grab = self.grab.as_ref()?;
        let value = grab.value?;
        (grab.node == node && grab.handle.component == component).then(|| fields.clone().with(&grab.handle.path, value))
    }

    /// The gizmos of `selected`, showing the drag in progress.
    fn gizmos(&self, selected: &Selected) -> Vec<Gizmo> {
        let preview_zone_2d = selected
            .attached
            .iter()
            .find(|attached| attached.component == super::room::ZONE_2D)
            .map(|attached| {
                (
                    self.previewed(&selected.node, &attached.component, &attached.fields)
                        .unwrap_or_else(|| attached.fields.clone()),
                    attached.enabled,
                )
            });
        let preview_zone_3d = selected
            .attached
            .iter()
            .find(|attached| attached.component == super::room::ZONE_3D)
            .map(|attached| {
                (
                    self.previewed(&selected.node, &attached.component, &attached.fields)
                        .unwrap_or_else(|| attached.fields.clone()),
                    attached.enabled,
                )
            });
        let zones = super::room::ZoneAttachment {
            zone_2d: preview_zone_2d.as_ref().map(|(fields, en)| (fields, *en)),
            zone_3d: preview_zone_3d.as_ref().map(|(fields, en)| (fields, *en)),
        };
        selected
            .attached
            .iter()
            .filter_map(|attached| {
                let previewed = self.previewed(&selected.node, &attached.component, &attached.fields);
                let fields = previewed.as_ref().unwrap_or(&attached.fields);
                gizmo::of_world(&attached.component, fields, zones, selected.pose)
            })
            .collect()
    }

    fn take_handle(&mut self, ray: Ray) -> Result<ToolResponse, EditorContextError> {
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
    dimensions = ["2d", "3d"]
)]
impl EditorTool for SpatialTool {
    fn on_pointer(
        &mut self,
        event: &ToolPointerEvent,
    ) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        let Some(ray) = Ray::new(event.ray_origin, event.ray_direction) else {
            return Ok(ToolResponse::Ignored);
        };
        self.eye = Some(ray.origin());
        match event.phase {
            ToolPointerPhase::Move => Ok(ToolResponse::Ignored),
            ToolPointerPhase::Down => Ok(self.take_handle(ray)?),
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

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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
        let is_source_3d = selected
            .attached
            .iter()
            .any(|attached| attached.component == source::SOURCE);
        let is_source_2d = selected
            .attached
            .iter()
            .any(|attached| attached.component == source::SOURCE_2D);
        match (selected.pose, is_source_3d, is_source_2d) {
            (super::geometry::WorldPose::ThreeD(pose), true, _) => {
                handle_segments.extend(paths::from_source_3d(pose.position)?);
            }
            (super::geometry::WorldPose::TwoD(pose), _, true) => {
                handle_segments.extend(paths::from_source_2d(pose.position)?);
            }
            _ => {}
        }
        for segment in handle_segments {
            draw.line(segment.from.to_array(), segment.to.to_array(), segment.color, true)?;
        }
        Ok(())
    }

    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.grab = None;
        Ok(())
    }
}

fn draw_shape(draw: &mut ToolDrawContext, shape: ToolShape) -> Result<(), ToolDrawError> {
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
