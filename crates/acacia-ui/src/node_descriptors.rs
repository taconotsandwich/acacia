//! World-aware authoring and loading codecs for `#[derive(NodeComponent)]` UI components.

use std::sync::Arc;

use acacia_core::AssetState;
use acacia_core::{AssetId, Entity};
use acacia_loader::{AssetServer, Handle};
use acacia_node::node_component::expect_table;
use acacia_node::{NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_ui_core::CompiledUiDocument;
use acacia_ui_mount::{RenderMode, TextRenderer, UICanvas};
use acacia_window::WindowId;

fn ui_canvas_deserialize_error(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "UICanvas".to_string(),
        message: message.into(),
    }
}

fn optional_entity_ref(
    world: &acacia_ecs::World,
    table: &acacia_binary::Table,
    field: &str,
) -> Result<Option<Entity>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(None);
    };
    let Some(stored) = value.as_str() else {
        return Err(ui_canvas_deserialize_error(format!("{field} must be a node id string")));
    };
    if stored.trim().is_empty() {
        return Ok(None);
    }
    let id = uuid::Uuid::parse_str(stored.trim())
        .map_err(|error| ui_canvas_deserialize_error(format!("invalid {field} UUID: {error}")))?;
    world
        .lookup_by_id(id)
        .ok_or_else(|| ui_canvas_deserialize_error(format!("{field} does not resolve to a node")))
        .map(Some)
}

fn validate_target_camera(world: &acacia_ecs::World, target_camera: Entity) -> Result<(), NodeError> {
    if acacia_ui_paint::is_ui_camera_target(world, target_camera) {
        return Ok(());
    }
    Err(ui_canvas_deserialize_error(
        "TargetCamera must reference a node with an enabled camera component",
    ))
}

fn validate_world_placement(world: &acacia_ecs::World, placement: Entity) -> Result<(), NodeError> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = (world, placement);
    #[cfg(feature = "dimension-2d")]
    if world
        .get_component::<acacia_ecs::transform2d::LocalTransform2D>(placement)
        .is_some()
    {
        return Ok(());
    }
    #[cfg(feature = "dimension-3d")]
    if world.get_component::<acacia_ecs::LocalTransform3D>(placement).is_some() {
        return Ok(());
    }
    Err(ui_canvas_deserialize_error(
        "WorldPlacement must reference a node in an enabled dimension",
    ))
}

fn validate_target_window(world: &acacia_ecs::World, target_window: WindowId) -> Result<WindowId, NodeError> {
    let valid = match world.get_resource::<acacia_window::Windows>() {
        Some(windows) => windows.contains(target_window),
        None => target_window == acacia_window::PRIMARY_WINDOW_ID,
    };
    if valid {
        Ok(target_window)
    } else {
        Err(ui_canvas_deserialize_error("TargetWindow does not exist"))
    }
}

fn validate_positive_vec2(field: &str, value: [f32; 2]) -> Result<(), NodeError> {
    if value[0].is_finite() && value[1].is_finite() && value[0] > 0.0 && value[1] > 0.0 {
        return Ok(());
    }
    Err(ui_canvas_deserialize_error(format!(
        "{field} must contain finite values greater than zero"
    )))
}

fn validate_canvas_fields(world: &acacia_ecs::World, canvas: &UICanvas) -> Result<(), NodeError> {
    validate_target_window(world, canvas.target_window)?;
    if canvas.mode == RenderMode::ScreenSpaceCamera {
        let Some(target_camera) = canvas.target_camera else {
            return Err(ui_canvas_deserialize_error(
                "TargetCamera is required when RenderMode is ScreenSpaceCamera",
            ));
        };
        validate_target_camera(world, target_camera)?;
    }
    if canvas.mode == RenderMode::WorldSpace {
        let Some(world_placement) = canvas.world_placement else {
            return Err(ui_canvas_deserialize_error(
                "WorldPlacement is required when RenderMode is WorldSpace",
            ));
        };
        validate_world_placement(world, world_placement)?;
    }
    validate_positive_vec2("ReferenceResolution", canvas.reference_resolution)?;
    if !canvas.match_width_or_height.is_finite() || !(0.0..=1.0).contains(&canvas.match_width_or_height) {
        return Err(ui_canvas_deserialize_error(
            "MatchWidthOrHeight must be finite and between 0 and 1",
        ));
    }
    if !canvas.pixels_per_unit.is_finite() || canvas.pixels_per_unit <= 0.0 {
        return Err(ui_canvas_deserialize_error(
            "PixelsPerUnit must be finite and greater than zero",
        ));
    }
    validate_positive_vec2("WorldSize", canvas.world_size)?;
    Ok(())
}

fn ui_document_handle(world: &acacia_ecs::World, document_id: AssetId) -> Handle<CompiledUiDocument> {
    if document_id == AssetId::NIL {
        return Handle::new(document_id);
    }
    world
        .get_resource::<AssetServer>()
        .map(|server| server.load::<CompiledUiDocument>(document_id))
        .filter(|handle| handle.state() != AssetState::Missing)
        .unwrap_or_else(|| Handle::new(document_id))
}

#[cfg(any(feature = "authoring", test))]
fn entity_ref_value(world: &acacia_ecs::World, target: Option<Entity>) -> acacia_binary::Value {
    let encoded = target
        .and_then(|entity| world.get_entity_id(entity))
        .map(|id| id.to_string())
        .unwrap_or_default();
    acacia_binary::Value::String(encoded)
}

fn with_ui_canvas_codecs(mut registration: NodeComponentDescriptor) -> NodeComponentDescriptor {
    registration.deserialize_fn = Arc::new(|world, entity, value| {
        let table = expect_table(value, "UICanvas")?;
        let mut canvas = UICanvas::decode_component(value)?;
        canvas.document = ui_document_handle(world, canvas.document.id());
        canvas.target_camera = optional_entity_ref(world, table, "TargetCamera")?;
        canvas.world_placement = optional_entity_ref(world, table, "WorldPlacement")?;
        validate_canvas_fields(world, &canvas)?;
        world.add_component(entity, canvas);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    if registration.serialize_fn.is_some() {
        registration.serialize_fn = Some(Arc::new(|world, entity| {
            let Some(canvas) = world.get_component::<UICanvas>(entity) else {
                return Ok(None);
            };
            let mut value = canvas.encode_component();
            if let acacia_binary::Value::Table(table) = &mut value {
                table.insert("TargetCamera".into(), entity_ref_value(world, canvas.target_camera));
                table.insert("WorldPlacement".into(), entity_ref_value(world, canvas.world_placement));
            }
            Ok(Some(value))
        }));
    }

    registration
}

fn with_text_renderer_codecs(mut registration: NodeComponentDescriptor) -> NodeComponentDescriptor {
    registration.deserialize_fn = Arc::new(|world, entity, value| {
        let renderer = TextRenderer::decode_component(value)?;
        renderer.validate().map_err(|message| NodeError::ComponentDeserialize {
            component: "TextRenderer".to_string(),
            message: message.to_string(),
        })?;
        world.add_component(entity, renderer);
        Ok(())
    });
    registration
}

/// Registers the derived `"acacia.ui.Canvas"` descriptor with world-aware entity,
/// window, and asset-loading codecs.
pub fn register_ui_canvas_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("UICanvas").is_some() {
        return;
    }
    registry.register_custom(with_ui_canvas_codecs(UICanvas::node_component_registration()));
}

/// Registers the derived `"acacia.ui.TextRenderer"` descriptor with range
/// validation enforced prior to component insertion.
pub fn register_text_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("TextRenderer").is_some() {
        return;
    }
    registry.register_custom(with_text_renderer_codecs(TextRenderer::node_component_registration()));
}

#[cfg(test)]
#[path = "tests/text_renderer_descriptor/mod.rs"]
mod tests;
