use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_window::WindowId;

use acacia_ui_core::CompiledUiDocument;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};

fn ui_canvas_deserialize_error(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "UICanvas".to_string(),
        message: message.into(),
    }
}

fn required_str<'a>(table: &'a acacia_binary::Table, field: &str) -> Result<&'a str, NodeError> {
    table
        .get(field)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ui_canvas_deserialize_error(format!("missing {field}")))
}

fn required_i64(table: &acacia_binary::Table, field: &str) -> Result<i64, NodeError> {
    table
        .get(field)
        .and_then(|v| v.as_integer())
        .ok_or_else(|| ui_canvas_deserialize_error(format!("missing {field}")))
}

fn required_f32(table: &acacia_binary::Table, field: &str) -> Result<f32, NodeError> {
    table
        .get(field)
        .and_then(toml_number_as_f32)
        .ok_or_else(|| ui_canvas_deserialize_error(format!("missing {field}")))
}

fn toml_number_as_f32(value: &acacia_binary::Value) -> Option<f32> {
    if let Some(value) = value.as_float() {
        Some(value as f32)
    } else {
        value.as_integer().map(|value| value as f32)
    }
}

fn required_bool(table: &acacia_binary::Table, field: &str) -> Result<bool, NodeError> {
    table
        .get(field)
        .and_then(|v| v.as_bool())
        .ok_or_else(|| ui_canvas_deserialize_error(format!("missing {field}")))
}

fn optional_entity_ref(
    world: &acacia_ecs::World,
    table: &acacia_binary::Table,
    field: &str,
) -> Result<Option<acacia_core::Entity>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(None);
    };
    let stored = value
        .as_str()
        .ok_or_else(|| ui_canvas_deserialize_error(format!("{field} must be a node id string")))?;
    if stored.trim().is_empty() {
        return Ok(None);
    }
    let id = uuid::Uuid::parse_str(stored)
        .map_err(|e| ui_canvas_deserialize_error(format!("invalid {field} UUID: {e}")))?;
    world
        .lookup_by_id(id)
        .ok_or_else(|| ui_canvas_deserialize_error(format!("{field} does not resolve to a node")))
        .map(Some)
}

fn validate_target_camera_component(
    world: &acacia_ecs::World,
    target_camera: acacia_core::Entity,
) -> Result<(), NodeError> {
    if acacia_ui_paint::is_ui_camera_target(world, target_camera) {
        return Ok(());
    }
    Err(ui_canvas_deserialize_error(
        "TargetCamera must reference a node with an enabled camera component",
    ))
}

fn validate_world_placement_component(
    world: &acacia_ecs::World,
    placement: acacia_core::Entity,
) -> Result<(), NodeError> {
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
    if world
        .get_component::<acacia_ecs::LocalTransform3D>(placement)
        .is_some()
    {
        return Ok(());
    }
    Err(ui_canvas_deserialize_error(
        "WorldPlacement must reference a node in an enabled dimension",
    ))
}

fn required_vec2(table: &acacia_binary::Table, field: &str) -> Result<[f32; 2], NodeError> {
    let values = table
        .get(field)
        .and_then(|v| v.as_array())
        .ok_or_else(|| ui_canvas_deserialize_error(format!("missing {field}")))?;
    if values.len() != 2 {
        return Err(ui_canvas_deserialize_error(format!(
            "{field} must contain exactly two numbers"
        )));
    }
    let x = toml_number_as_f32(&values[0])
        .ok_or_else(|| ui_canvas_deserialize_error(format!("{field}[0] must be a number")))?;
    let y = toml_number_as_f32(&values[1])
        .ok_or_else(|| ui_canvas_deserialize_error(format!("{field}[1] must be a number")))?;
    Ok([x, y])
}

fn validate_target_window(
    world: &acacia_ecs::World,
    target_window: WindowId,
) -> Result<WindowId, NodeError> {
    if let Some(windows) = world.get_resource::<acacia_window::Windows>() {
        if !windows.contains(target_window) {
            return Err(ui_canvas_deserialize_error("TargetWindow does not exist"));
        }
        return Ok(target_window);
    }
    if target_window != acacia_window::PRIMARY_WINDOW_ID {
        return Err(ui_canvas_deserialize_error("TargetWindow does not exist"));
    }
    Ok(target_window)
}

fn ui_document_handle(
    world: &acacia_ecs::World,
    document_id: AssetId,
) -> Handle<CompiledUiDocument> {
    if document_id == AssetId::NIL {
        return Handle::new(document_id);
    }

    world
        .get_resource::<AssetServer>()
        .map(|server| server.load::<CompiledUiDocument>(document_id))
        .filter(|handle| handle.state() != HandleState::Missing)
        .unwrap_or_else(|| Handle::new(document_id))
}

pub fn register_ui_canvas_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("UICanvas").is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<UICanvas>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(canvas) = world.get_component::<UICanvas>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Document".into(),
            acacia_binary::Value::String(canvas.document.id().uuid().to_string()),
        );
        let mode_str = match canvas.mode {
            RenderMode::ScreenSpaceOverlay => "ScreenSpaceOverlay",
            RenderMode::ScreenSpaceCamera => "ScreenSpaceCamera",
            RenderMode::WorldSpace => "WorldSpace",
        };
        table.insert(
            "RenderMode".into(),
            acacia_binary::Value::String(mode_str.into()),
        );
        let scale_mode_str = match canvas.scale_mode {
            CanvasScaleMode::ConstantPixelSize => "ConstantPixelSize",
            CanvasScaleMode::ScaleWithScreenSize => "ScaleWithScreenSize",
            CanvasScaleMode::ConstantPhysicalSize => "ConstantPhysicalSize",
        };
        table.insert(
            "ScaleMode".into(),
            acacia_binary::Value::String(scale_mode_str.into()),
        );
        table.insert(
            "TargetWindow".into(),
            acacia_binary::Value::Integer(canvas.target_window.0 as i64),
        );
        table.insert(
            "SortOrder".into(),
            acacia_binary::Value::Integer(canvas.sort_order as i64),
        );
        table.insert(
            "TargetCamera".into(),
            acacia_binary::Value::String(
                canvas
                    .target_camera
                    .and_then(|entity| world.get_entity_id(entity))
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
            ),
        );
        table.insert(
            "WorldPlacement".into(),
            acacia_binary::Value::String(
                canvas
                    .world_placement
                    .and_then(|entity| world.get_entity_id(entity))
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
            ),
        );
        table.insert(
            "ReferenceResolution".into(),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(canvas.reference_resolution[0] as f64),
                acacia_binary::Value::Float(canvas.reference_resolution[1] as f64),
            ]),
        );
        let screen_match_mode_str = match canvas.screen_match_mode {
            CanvasScreenMatchMode::MatchWidthOrHeight => "MatchWidthOrHeight",
            CanvasScreenMatchMode::Expand => "Expand",
            CanvasScreenMatchMode::Shrink => "Shrink",
        };
        table.insert(
            "ScreenMatchMode".into(),
            acacia_binary::Value::String(screen_match_mode_str.into()),
        );
        table.insert(
            "MatchWidthOrHeight".into(),
            acacia_binary::Value::Float(canvas.match_width_or_height as f64),
        );
        table.insert(
            "PixelsPerUnit".into(),
            acacia_binary::Value::Float(canvas.pixels_per_unit as f64),
        );
        table.insert(
            "WorldSize".into(),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(canvas.world_size[0] as f64),
                acacia_binary::Value::Float(canvas.world_size[1] as f64),
            ]),
        );
        table.insert(
            "DepthTest".into(),
            acacia_binary::Value::Boolean(canvas.depth_test),
        );
        table.insert(
            "FaceCamera".into(),
            acacia_binary::Value::Boolean(canvas.face_camera),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "UICanvas".to_string(),
                message: "expected value table".to_string(),
            })?;

        let doc_uuid_str = required_str(table, "Document")?;
        let doc_uuid = uuid::Uuid::parse_str(doc_uuid_str)
            .map_err(|e| ui_canvas_deserialize_error(format!("invalid Document UUID: {e}")))?;
        let document = ui_document_handle(world, AssetId::from_uuid(doc_uuid));

        let mode_str = required_str(table, "RenderMode")?;
        let mode = match mode_str {
            "ScreenSpaceOverlay" => RenderMode::ScreenSpaceOverlay,
            "ScreenSpaceCamera" => RenderMode::ScreenSpaceCamera,
            "WorldSpace" => RenderMode::WorldSpace,
            _ => {
                return Err(ui_canvas_deserialize_error(format!(
                    "invalid RenderMode '{mode_str}'"
                )));
            }
        };

        let scale_mode_str = required_str(table, "ScaleMode")?;
        let scale_mode = match scale_mode_str {
            "ConstantPixelSize" => CanvasScaleMode::ConstantPixelSize,
            "ScaleWithScreenSize" => CanvasScaleMode::ScaleWithScreenSize,
            "ConstantPhysicalSize" => CanvasScaleMode::ConstantPhysicalSize,
            _ => {
                return Err(ui_canvas_deserialize_error(format!(
                    "invalid ScaleMode '{scale_mode_str}'"
                )));
            }
        };

        let target_window_value = required_i64(table, "TargetWindow")?;
        if target_window_value < 0 {
            return Err(ui_canvas_deserialize_error(
                "TargetWindow must be non-negative",
            ));
        }
        let target_window = validate_target_window(world, WindowId(target_window_value as u64))?;
        let sort_order = i32::try_from(required_i64(table, "SortOrder")?).map_err(|_| {
            ui_canvas_deserialize_error("SortOrder must fit in a signed 32-bit integer")
        })?;
        let target_camera = optional_entity_ref(world, table, "TargetCamera")?;
        if mode == RenderMode::ScreenSpaceCamera {
            let Some(target_camera) = target_camera else {
                return Err(ui_canvas_deserialize_error(
                    "TargetCamera is required when RenderMode is ScreenSpaceCamera",
                ));
            };
            validate_target_camera_component(world, target_camera)?;
        }
        let world_placement = optional_entity_ref(world, table, "WorldPlacement")?;
        if mode == RenderMode::WorldSpace {
            let Some(world_placement) = world_placement else {
                return Err(ui_canvas_deserialize_error(
                    "WorldPlacement is required when RenderMode is WorldSpace",
                ));
            };
            validate_world_placement_component(world, world_placement)?;
        }
        let reference_resolution = required_vec2(table, "ReferenceResolution")?;
        if !reference_resolution[0].is_finite()
            || !reference_resolution[1].is_finite()
            || reference_resolution[0] <= 0.0
            || reference_resolution[1] <= 0.0
        {
            return Err(ui_canvas_deserialize_error(
                "ReferenceResolution must contain finite values greater than zero",
            ));
        }
        let screen_match_mode_str = required_str(table, "ScreenMatchMode")?;
        let screen_match_mode = match screen_match_mode_str {
            "MatchWidthOrHeight" => CanvasScreenMatchMode::MatchWidthOrHeight,
            "Expand" => CanvasScreenMatchMode::Expand,
            "Shrink" => CanvasScreenMatchMode::Shrink,
            _ => {
                return Err(ui_canvas_deserialize_error(format!(
                    "invalid ScreenMatchMode '{screen_match_mode_str}'"
                )));
            }
        };
        let match_width_or_height = required_f32(table, "MatchWidthOrHeight")?;
        if !match_width_or_height.is_finite() || !(0.0..=1.0).contains(&match_width_or_height) {
            return Err(ui_canvas_deserialize_error(
                "MatchWidthOrHeight must be finite and between 0 and 1",
            ));
        }
        let pixels_per_unit = required_f32(table, "PixelsPerUnit")?;
        if !pixels_per_unit.is_finite() || pixels_per_unit <= 0.0 {
            return Err(ui_canvas_deserialize_error(
                "PixelsPerUnit must be finite and greater than zero",
            ));
        }
        let world_size = required_vec2(table, "WorldSize")?;
        if !world_size[0].is_finite()
            || !world_size[1].is_finite()
            || world_size[0] <= 0.0
            || world_size[1] <= 0.0
        {
            return Err(ui_canvas_deserialize_error(
                "WorldSize must contain finite values greater than zero",
            ));
        }
        let depth_test = required_bool(table, "DepthTest")?;
        let face_camera = required_bool(table, "FaceCamera")?;

        let canvas = UICanvas {
            document,
            mode,
            scale_mode,
            target_window,
            sort_order,
            target_camera,
            world_placement,
            reference_resolution,
            screen_match_mode,
            match_width_or_height,
            pixels_per_unit,
            world_size,
            depth_test,
            face_camera,
        };
        world.add_component(entity, canvas);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Document".into(),
            acacia_binary::Value::String("00000000-0000-0000-0000-000000000000".into()),
        );
        table.insert(
            "RenderMode".into(),
            acacia_binary::Value::String("ScreenSpaceOverlay".into()),
        );
        table.insert(
            "ScaleMode".into(),
            acacia_binary::Value::String("ConstantPixelSize".into()),
        );
        table.insert("TargetWindow".into(), acacia_binary::Value::Integer(0));
        table.insert("SortOrder".into(), acacia_binary::Value::Integer(0));
        table.insert(
            "TargetCamera".into(),
            acacia_binary::Value::String(String::new()),
        );
        table.insert(
            "WorldPlacement".into(),
            acacia_binary::Value::String(String::new()),
        );
        table.insert(
            "ReferenceResolution".into(),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(960.0),
                acacia_binary::Value::Float(540.0),
            ]),
        );
        table.insert(
            "ScreenMatchMode".into(),
            acacia_binary::Value::String("MatchWidthOrHeight".into()),
        );
        table.insert(
            "MatchWidthOrHeight".into(),
            acacia_binary::Value::Float(0.5),
        );
        table.insert("PixelsPerUnit".into(), acacia_binary::Value::Float(100.0));
        table.insert(
            "WorldSize".into(),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(1.0),
                acacia_binary::Value::Float(1.0),
            ]),
        );
        table.insert("DepthTest".into(), acacia_binary::Value::Boolean(true));
        table.insert("FaceCamera".into(), acacia_binary::Value::Boolean(false));
        Ok(acacia_binary::Value::Table(table))
    }));

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.ui.Canvas").unwrap(),
        "UICanvas",
        "UI Canvas",
        desc::ComponentCategory::Ui,
        desc::ComponentClassification::authoring(),
        // UICanvas functions without a transform (screen-space mode) and only
        // consumes one opportunistically in world-space mode, so it is `Any` and
        // may attach to a general node -- the spec precedent for this field.
        desc::ComponentDimension::Any,
    )
    .with_icon(desc::EditorIcons::RECTANGLE_GROUP);
    component_descriptor.fields = vec![
        desc::field_descriptor!(
            "Document",
            "Document",
            desc::FieldType::AssetRef { asset_type: None },
        ),
        desc::field_descriptor!(
            "RenderMode",
            "Render Mode",
            desc::enum_field_type!(vec![
                "ScreenSpaceOverlay".to_string(),
                "ScreenSpaceCamera".to_string(),
                "WorldSpace".to_string(),
            ]),
        ),
        desc::field_descriptor!(
            "ScaleMode",
            "Scale Mode",
            desc::enum_field_type!(vec![
                "ConstantPixelSize".to_string(),
                "ScaleWithScreenSize".to_string(),
                "ConstantPhysicalSize".to_string(),
            ]),
        ),
        desc::field_descriptor!("TargetWindow", "Target Window", desc::FieldType::U64),
        desc::field_descriptor!("SortOrder", "Sort Order", desc::FieldType::I32),
        desc::field_descriptor!("TargetCamera", "Target Camera", desc::FieldType::EntityRef),
        desc::field_descriptor!(
            "WorldPlacement",
            "World Placement",
            desc::FieldType::EntityRef,
        ),
        desc::field_descriptor!(
            "ReferenceResolution",
            "Reference Resolution",
            desc::FieldType::Vec2,
        ),
        desc::field_descriptor!(
            "ScreenMatchMode",
            "Screen Match Mode",
            desc::enum_field_type!(vec![
                "MatchWidthOrHeight".to_string(),
                "Expand".to_string(),
                "Shrink".to_string(),
            ]),
        ),
        desc::field_descriptor!(
            "MatchWidthOrHeight",
            "Match Width Or Height",
            desc::FieldType::F32,
        ),
        desc::field_descriptor!("PixelsPerUnit", "Pixels Per Unit", desc::FieldType::F32),
        desc::field_descriptor!("WorldSize", "World Size", desc::FieldType::Vec2),
        desc::field_descriptor!("DepthTest", "Depth Test", desc::FieldType::Bool),
        desc::field_descriptor!("FaceCamera", "Face Camera", desc::FieldType::Bool),
    ];

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "UICanvas",
        component_descriptor,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}
