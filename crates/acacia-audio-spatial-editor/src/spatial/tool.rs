//! The scene view's tool for spatial audio. It draws the active node's
//! listener axes, rooms, portals, emitters and acoustic paths, declares its
//! interactive handles to the editor host, and writes live field edits inside
//! the host's drag undo scope. A source's ranges are the World View guide's
//! (`super::world_view`), drawn whatever tool is active.

use acacia_editor_protocol::viewport::{GizmoDepthMode, ToolShape};
use acacia_editor_rs::{EditorTool, ToolDrawContext, ToolDrawError, ToolHandleEvent, ToolHandlePhase, editor_tool};

use super::{
    geometry::Segment,
    gizmo::{self, Gizmo},
    handle::Handle,
    paths,
    scene::{self, Selected},
    source,
};

acacia_editor_rs::package_asset!("spatial/gizmo.png");

#[derive(Default)]
struct SpatialTool {
    node: Option<String>,
    handles: Vec<(u64, Handle)>,
    active: Option<(String, Handle)>,
}

impl SpatialTool {
    fn gizmos(selected: &Selected) -> Vec<Gizmo> {
        let zones = super::room::ZoneAttachment::from_attached(&selected.attached);
        selected
            .attached
            .iter()
            .filter_map(|attached| gizmo::of_world(&attached.component, &attached.fields, zones, selected.pose))
            .collect()
    }
}

#[editor_tool(
    "acacia-audio.spatial",
    name = "Spatial Audio",
    icon = "package://acacia-audio/spatial/gizmo.png",
    dimensions = ["2d", "3d"]
)]
impl EditorTool for SpatialTool {
    fn on_handle(&mut self, event: &ToolHandleEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        match event.phase {
            ToolHandlePhase::Started => {
                self.active = self.node.as_ref().and_then(|node| {
                    self.handles
                        .iter()
                        .find(|(id, _)| *id == event.id)
                        .map(|(_, handle)| (node.clone(), handle.clone()))
                });
            }
            ToolHandlePhase::Changed => {
                let Some((node, handle)) = &self.active else {
                    return Ok(());
                };
                if let Some(value) = handle.evaluate(event.value) {
                    scene::set_value(node, handle.component, &handle.path, value)?;
                }
            }
            ToolHandlePhase::Ended | ToolHandlePhase::Cancelled | ToolHandlePhase::Clicked => {
                self.active = None;
            }
        }
        Ok(())
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(selected) = scene::selected()? else {
            self.node = None;
            self.handles.clear();
            return Ok(());
        };
        let mut next_id = 1_u64;
        self.node = Some(selected.node.clone());
        self.handles.clear();
        for gizmo in Self::gizmos(&selected) {
            for shape in gizmo.shapes {
                draw_shape(draw, shape)?;
            }
            for handle in gizmo.handles {
                let id = next_id;
                next_id += 1;
                draw.handle(handle.to_tool_handle(id, selected.pose))?;
                self.handles.push((id, handle));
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
        let mut path_segments: Vec<Segment> = Vec::new();
        match (selected.pose, is_source_3d, is_source_2d) {
            (super::geometry::WorldPose::ThreeD(pose), true, _) => {
                path_segments.extend(paths::from_source_3d(pose.position)?);
            }
            (super::geometry::WorldPose::TwoD(pose), _, true) => {
                path_segments.extend(paths::from_source_2d(pose.position)?);
            }
            _ => {}
        }
        for segment in path_segments {
            draw.line(
                segment.from.to_array(),
                segment.to.to_array(),
                segment.color,
                GizmoDepthMode::Overlay,
            )?;
        }
        Ok(())
    }

    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.active = None;
        self.node = None;
        self.handles.clear();
        Ok(())
    }
}

fn draw_shape(draw: &mut ToolDrawContext, shape: ToolShape) -> Result<(), ToolDrawError> {
    match shape {
        ToolShape::Line {
            from,
            to,
            color,
            depth_mode,
        } => draw.line(from, to, color, depth_mode),
        ToolShape::WireBox {
            center,
            rotation: Some(rotation),
            size,
            color,
            depth_mode,
        } => draw.oriented_wire_box(center, rotation, size, color, depth_mode),
        ToolShape::WireBox {
            center,
            rotation: None,
            size,
            color,
            depth_mode,
        } => draw.wire_box(center, size, color, depth_mode),
        ToolShape::WireSphere {
            center,
            rotation,
            radius,
            color,
            depth_mode,
        } => draw.wire_sphere(center, rotation, radius, color, depth_mode),
        ToolShape::WireDisc {
            center,
            normal,
            radius,
            color,
            depth_mode,
        } => draw.wire_disc(center, normal, radius, color, depth_mode),
        _ => Ok(()),
    }
}
