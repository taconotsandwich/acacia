//! Interactive 2D and 3D scene tools for `Zone2D` and `Zone3D` bounds and falloff handles.

use acacia_core::engine::ToScript;
use acacia_editor_protocol::routes::api::{
    EDITOR_SESSION_INSPECTOR_INSPECT, EDITOR_SESSION_INSPECTOR_SET_VALUE, EDITOR_SESSION_SELECTION_ACTIVE,
    EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D, EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
};
use acacia_editor_rs::{
    EditorContext, EditorContextError, EditorTool, PropertyValue, ToolDrawContext, ToolDrawError, ToolHandleEvent,
    ToolHandlePhase, ToolHandleValue, editor_tool,
};
use acacia_zone::{ZoneShape2D, ZoneShape3D};
use glam::{Quat, Vec2, Vec3};
use serde_json::{Value, json};

use crate::gizmos::geometry::{GizmoPrimitive, build_zone_2d_gizmos, build_zone_3d_gizmos};
use crate::gizmos::handles::{
    EditedZoneProperty, ZoneHandle2D, ZoneHandle3D, build_handles_2d, build_handles_3d, drag_handle_2d, drag_handle_3d,
};

acacia_editor_rs::package_asset!("zone/gizmo.png");

/// Interactive 2D viewport gizmo and handle tool for `Zone2D` components.
#[derive(Default)]
pub struct ZoneTool2D {
    node: Option<String>,
    handles: Vec<(u64, ZoneHandle2D)>,
    active: Option<(String, ZoneHandle2D)>,
}

/// Interactive 3D viewport gizmo and handle tool for `Zone3D` components.
#[derive(Default)]
pub struct ZoneTool3D {
    node: Option<String>,
    handles: Vec<(u64, ZoneHandle3D)>,
    active: Option<(String, ZoneHandle3D)>,
}

#[editor_tool(
    "acacia-zone.bounds-2d",
    name = "Zone Bounds 2D",
    icon = "package://acacia-core/zone/gizmo.png",
    dimensions = ["2d"]
)]
impl EditorTool for ZoneTool2D {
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
                let (Some((node, handle)), ToolHandleValue::Position2D { value }) = (&self.active, event.value) else {
                    return Ok(());
                };
                if let Some(dragged) = drag_handle_2d(handle, Vec2::from_array(value)) {
                    commit_inspector_value(node, "Zone2D", &dragged.path, dragged.value)?;
                }
            }
            ToolHandlePhase::Ended | ToolHandlePhase::Cancelled | ToolHandlePhase::Clicked => {
                self.active = None;
            }
        }
        Ok(())
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(selected) = read_selected_zone_2d()? else {
            self.node = None;
            self.handles.clear();
            return Ok(());
        };
        if let Ok(gizmo) = build_zone_2d_gizmos(
            &selected.shape,
            selected.position,
            selected.rotation,
            selected.scale,
            selected.blend_distance,
            0.0,
        ) {
            emit_primitives(draw, &gizmo.primitives)?;
        }
        let handles = build_handles_2d(
            &selected.shape,
            selected.position,
            selected.rotation,
            selected.scale,
            selected.blend_distance,
        );
        self.node = Some(selected.node);
        self.handles.clear();
        for (index, handle) in handles.into_iter().enumerate() {
            let id = (index + 1) as u64;
            draw.handle(handle.to_tool_handle(id))?;
            self.handles.push((id, handle));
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

#[editor_tool(
    "acacia-zone.bounds-3d",
    name = "Zone Bounds 3D",
    icon = "package://acacia-core/zone/gizmo.png",
    dimensions = ["3d"]
)]
impl EditorTool for ZoneTool3D {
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
                let (Some((node, handle)), ToolHandleValue::Position3D { value }) = (&self.active, event.value) else {
                    return Ok(());
                };
                if let Some(dragged) = drag_handle_3d(handle, Vec3::from_array(value)) {
                    commit_inspector_value(node, "Zone3D", &dragged.path, dragged.value)?;
                }
            }
            ToolHandlePhase::Ended | ToolHandlePhase::Cancelled | ToolHandlePhase::Clicked => {
                self.active = None;
            }
        }
        Ok(())
    }

    fn on_draw(&mut self, draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(selected) = read_selected_zone_3d()? else {
            self.node = None;
            self.handles.clear();
            return Ok(());
        };
        if let Ok(gizmo) = build_zone_3d_gizmos(
            &selected.shape,
            selected.position,
            selected.rotation,
            selected.scale,
            selected.blend_distance,
        ) {
            emit_primitives(draw, &gizmo.primitives)?;
        }
        let handles = build_handles_3d(
            &selected.shape,
            selected.position,
            selected.rotation,
            selected.scale,
            selected.blend_distance,
        );
        self.node = Some(selected.node);
        self.handles.clear();
        for (index, handle) in handles.into_iter().enumerate() {
            let id = (index + 1) as u64;
            draw.handle(handle.to_tool_handle(id))?;
            self.handles.push((id, handle));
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

struct SelectedZone2D {
    node: String,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    shape: ZoneShape2D,
    blend_distance: f32,
}

struct SelectedZone3D {
    node: String,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    shape: ZoneShape3D,
    blend_distance: f32,
}

fn emit_primitives(draw: &mut ToolDrawContext, primitives: &[GizmoPrimitive]) -> Result<(), ToolDrawError> {
    for primitive in primitives {
        match *primitive {
            GizmoPrimitive::Line {
                from,
                to,
                color,
                depth_mode,
            } => draw.line(from, to, color, depth_mode)?,
            GizmoPrimitive::WireBox {
                center,
                rotation: Some(rotation),
                size,
                color,
                depth_mode,
            } => draw.oriented_wire_box(center, rotation, size, color, depth_mode)?,
            GizmoPrimitive::WireBox {
                center,
                rotation: None,
                size,
                color,
                depth_mode,
            } => draw.wire_box(center, size, color, depth_mode)?,
            GizmoPrimitive::WireSphere {
                center,
                rotation,
                radius,
                color,
                depth_mode,
            } => draw.wire_sphere(center, Some(rotation), radius, color, depth_mode)?,
            GizmoPrimitive::WireDisc {
                center,
                normal,
                radius,
                color,
                depth_mode,
            } => draw.wire_disc(center, normal, radius, color, depth_mode)?,
            GizmoPrimitive::ScreenSquare { at, pixels, color } => draw.screen_square(at, pixels, color)?,
        }
    }
    Ok(())
}

fn commit_inspector_value(
    node: &str,
    component: &str,
    path: &str,
    value: EditedZoneProperty,
) -> Result<(), EditorContextError> {
    let property = match value {
        EditedZoneProperty::Float(v) => PropertyValue::float(f64::from(v)),
        EditedZoneProperty::Vec2(v) => PropertyValue::vec2(Vec2::from_array(v)),
        EditedZoneProperty::Vec3(v) => PropertyValue::vec3(Vec3::from_array(v)),
    };
    EditorContext::current()?
        .invoke(
            EDITOR_SESSION_INSPECTOR_SET_VALUE,
            json!({
                "node": node,
                "componentType": component,
                "path": path,
                "value": property,
            }),
        )
        .map(|_| ())
}

fn active_node() -> Result<Option<(EditorContext, String)>, EditorContextError> {
    let context = EditorContext::current()?;
    let selection = context.invoke(EDITOR_SESSION_SELECTION_ACTIVE, json!({}))?;
    let Some(node) = selection.as_str() else {
        return Ok(None);
    };
    if node.is_empty() {
        return Ok(None);
    }
    Ok(Some((context, node.to_string())))
}

fn inspect_component<'a>(inspected: &'a Value, component_name: &str) -> Option<&'a serde_json::Map<String, Value>> {
    let components = inspected.get("components")?.as_array()?;
    let component = components.iter().find(|entry| {
        entry.get("type").and_then(Value::as_str) == Some(component_name)
            || entry.get("name").and_then(Value::as_str) == Some(component_name)
    })?;
    component.get("fields")?.as_object()
}

fn read_selected_zone_2d() -> Result<Option<SelectedZone2D>, EditorContextError> {
    let Some((context, node)) = active_node()? else {
        return Ok(None);
    };
    let inspected = context.invoke(EDITOR_SESSION_INSPECTOR_INSPECT, json!({ "node": &node }))?;
    let Some(fields) = inspect_component(&inspected, "Zone2D") else {
        return Ok(None);
    };
    let Ok(tx) = context.invoke(
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D,
        json!({ "node": &node, "worldSpace": true }),
    ) else {
        return Ok(None);
    };
    let position = parse_vec2(tx.get("position")).unwrap_or(Vec2::ZERO);
    let rotation = tx.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let scale = parse_vec2(tx.get("scale")).unwrap_or(Vec2::ONE);
    let shape = parse_zone_shape_2d(fields);
    let blend_distance = fields.get("BlendDistance").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Ok(Some(SelectedZone2D {
        node,
        position,
        rotation,
        scale,
        shape,
        blend_distance,
    }))
}

fn read_selected_zone_3d() -> Result<Option<SelectedZone3D>, EditorContextError> {
    let Some((context, node)) = active_node()? else {
        return Ok(None);
    };
    let inspected = context.invoke(EDITOR_SESSION_INSPECTOR_INSPECT, json!({ "node": &node }))?;
    let Some(fields) = inspect_component(&inspected, "Zone3D") else {
        return Ok(None);
    };
    let Ok(tx) = context.invoke(
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
        json!({ "node": &node, "worldSpace": true }),
    ) else {
        return Ok(None);
    };
    let position = parse_vec3(tx.get("position")).unwrap_or(Vec3::ZERO);
    let rotation = parse_quat(tx.get("rotation")).unwrap_or(Quat::IDENTITY);
    let scale = parse_vec3(tx.get("scale")).unwrap_or(Vec3::ONE);
    let shape = parse_zone_shape_3d(fields);
    let blend_distance = fields.get("BlendDistance").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Ok(Some(SelectedZone3D {
        node,
        position,
        rotation,
        scale,
        shape,
        blend_distance,
    }))
}

fn parse_zone_shape_2d(fields: &serde_json::Map<String, Value>) -> ZoneShape2D {
    match fields.get("Shape").and_then(Value::as_str).unwrap_or("Global") {
        "Rect" => ZoneShape2D::Rect {
            size: parse_vec2(fields.get("Size")).unwrap_or(Vec2::ONE).to_script(),
        },
        "Circle" => ZoneShape2D::Circle {
            radius: fields.get("Radius").and_then(Value::as_f64).unwrap_or(0.5) as f32,
        },
        "Capsule" => ZoneShape2D::Capsule {
            radius: fields.get("Radius").and_then(Value::as_f64).unwrap_or(0.5) as f32,
            half_height: fields.get("HalfHeight").and_then(Value::as_f64).unwrap_or(0.5) as f32,
        },
        "Polygon" => ZoneShape2D::Polygon {
            points: fields
                .get("Points")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| parse_vec2(Some(item)).to_script())
                        .collect()
                })
                .unwrap_or_default(),
        },
        _ => ZoneShape2D::Global,
    }
}

fn parse_zone_shape_3d(fields: &serde_json::Map<String, Value>) -> ZoneShape3D {
    match fields.get("Shape").and_then(Value::as_str).unwrap_or("Global") {
        "Box" => ZoneShape3D::Box {
            size: parse_vec3(fields.get("Size")).unwrap_or(Vec3::ONE).to_script(),
        },
        "Sphere" => ZoneShape3D::Sphere {
            radius: fields.get("Radius").and_then(Value::as_f64).unwrap_or(0.5) as f32,
        },
        "Capsule" => ZoneShape3D::Capsule {
            radius: fields.get("Radius").and_then(Value::as_f64).unwrap_or(0.5) as f32,
            half_height: fields.get("HalfHeight").and_then(Value::as_f64).unwrap_or(0.5) as f32,
        },
        "Cylinder" => ZoneShape3D::Cylinder {
            radius: fields.get("Radius").and_then(Value::as_f64).unwrap_or(0.5) as f32,
            half_height: fields.get("HalfHeight").and_then(Value::as_f64).unwrap_or(0.5) as f32,
        },
        "ConvexHull" => ZoneShape3D::ConvexHull {
            points: fields
                .get("Points")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| parse_vec3(Some(item)).to_script())
                        .collect()
                })
                .unwrap_or_default(),
        },
        _ => ZoneShape3D::Global,
    }
}

fn parse_vec2(value: Option<&Value>) -> Option<Vec2> {
    let v = value?;
    if let Some(arr) = v.as_array()
        && arr.len() >= 2
    {
        return Some(Vec2::new(arr[0].as_f64()? as f32, arr[1].as_f64()? as f32));
    }
    Some(Vec2::new(v.get("x")?.as_f64()? as f32, v.get("y")?.as_f64()? as f32))
}

fn parse_vec3(value: Option<&Value>) -> Option<Vec3> {
    let v = value?;
    if let Some(arr) = v.as_array()
        && arr.len() >= 3
    {
        return Some(Vec3::new(
            arr[0].as_f64()? as f32,
            arr[1].as_f64()? as f32,
            arr[2].as_f64()? as f32,
        ));
    }
    Some(Vec3::new(
        v.get("x")?.as_f64()? as f32,
        v.get("y")?.as_f64()? as f32,
        v.get("z")?.as_f64()? as f32,
    ))
}

fn parse_quat(value: Option<&Value>) -> Option<Quat> {
    let v = value?;
    if let Some(arr) = v.as_array()
        && arr.len() >= 4
    {
        return Some(
            Quat::from_xyzw(
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
                arr[3].as_f64()? as f32,
            )
            .normalize(),
        );
    }
    Some(
        Quat::from_xyzw(
            v.get("x")?.as_f64()? as f32,
            v.get("y")?.as_f64()? as f32,
            v.get("z")?.as_f64()? as f32,
            v.get("w")?.as_f64()? as f32,
        )
        .normalize(),
    )
}

#[cfg(test)]
#[path = "../tests/tools.rs"]
mod tests;
