use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::canvas::{RenderMode, UICanvas};
use crate::document::UIDocument;

fn ui_document_handle(world: &acacia_ecs::World, document_id: AssetId) -> Handle<UIDocument> {
    if document_id == AssetId::NIL {
        return Handle::new(document_id);
    }

    world
        .get_resource::<AssetServer>()
        .map(|server| server.load::<UIDocument>(document_id))
        .filter(|handle| handle.state() != HandleState::Missing)
        .unwrap_or_else(|| Handle::new(document_id))
}

pub fn register_ui_canvas_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("UICanvas").is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<UICanvas>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let canvas = world.get_component::<UICanvas>(entity)?;
        let mut table = toml::map::Map::new();
        table.insert(
            "Document".into(),
            toml::Value::String(canvas.document.id().uuid().to_string()),
        );
        let mode_str = match canvas.mode {
            RenderMode::ScreenSpaceOverlay => "ScreenSpaceOverlay",
            RenderMode::ScreenSpaceCamera => "ScreenSpaceCamera",
            RenderMode::WorldSpace => "WorldSpace",
        };
        table.insert("RenderMode".into(), toml::Value::String(mode_str.into()));
        table.insert(
            "SortOrder".into(),
            toml::Value::Integer(canvas.sort_order as i64),
        );
        table.insert(
            "PixelsPerUnit".into(),
            toml::Value::Float(canvas.pixels_per_unit as f64),
        );
        table.insert(
            "WorldSize".into(),
            toml::Value::Array(vec![
                toml::Value::Float(canvas.world_size[0] as f64),
                toml::Value::Float(canvas.world_size[1] as f64),
            ]),
        );
        table.insert("DepthTest".into(), toml::Value::Boolean(canvas.depth_test));
        table.insert(
            "FaceCamera".into(),
            toml::Value::Boolean(canvas.face_camera),
        );
        Some(toml::Value::Table(table))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "UICanvas".to_string(),
                message: "expected TOML table".to_string(),
            })?;

        let doc_uuid_str = table
            .get("Document")
            .and_then(|v| v.as_str())
            .unwrap_or("00000000-0000-0000-0000-000000000000");
        let doc_uuid =
            uuid::Uuid::parse_str(doc_uuid_str).map_err(|e| NodeError::ComponentDeserialize {
                component: "UICanvas".to_string(),
                message: format!("invalid Document UUID: {e}"),
            })?;
        let document = ui_document_handle(world, AssetId::from_uuid(doc_uuid));

        let mode_str = table
            .get("RenderMode")
            .and_then(|v| v.as_str())
            .unwrap_or("ScreenSpaceOverlay");
        let mode = match mode_str {
            "ScreenSpaceCamera" => RenderMode::ScreenSpaceCamera,
            "WorldSpace" => RenderMode::WorldSpace,
            _ => RenderMode::ScreenSpaceOverlay,
        };

        let sort_order = table
            .get("SortOrder")
            .and_then(|v| v.as_integer())
            .unwrap_or(0) as i32;
        let pixels_per_unit = table
            .get("PixelsPerUnit")
            .and_then(|v| v.as_float())
            .unwrap_or(100.0) as f32;
        let world_size = table
            .get("WorldSize")
            .and_then(|v| v.as_array())
            .and_then(|values| {
                if values.len() != 2 {
                    return None;
                }
                Some([
                    values[0].as_float().unwrap_or(1.0) as f32,
                    values[1].as_float().unwrap_or(1.0) as f32,
                ])
            })
            .unwrap_or([1.0, 1.0]);
        let depth_test = table
            .get("DepthTest")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let face_camera = table
            .get("FaceCamera")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let canvas = UICanvas {
            document,
            mode,
            sort_order,
            target_camera: None,
            pixels_per_unit,
            world_size,
            depth_test,
            face_camera,
        };
        world.add_component(entity, canvas);
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = toml::map::Map::new();
        table.insert(
            "Document".into(),
            toml::Value::String("00000000-0000-0000-0000-000000000000".into()),
        );
        table.insert(
            "RenderMode".into(),
            toml::Value::String("ScreenSpaceOverlay".into()),
        );
        table.insert("SortOrder".into(), toml::Value::Integer(0));
        table.insert("PixelsPerUnit".into(), toml::Value::Float(100.0));
        table.insert(
            "WorldSize".into(),
            toml::Value::Array(vec![toml::Value::Float(1.0), toml::Value::Float(1.0)]),
        );
        table.insert("DepthTest".into(), toml::Value::Boolean(true));
        table.insert("FaceCamera".into(), toml::Value::Boolean(false));
        toml::Value::Table(table)
    }));

    let mut component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.ui.Canvas").unwrap(),
        "UICanvas",
        "UI Canvas",
        desc::ComponentCategory::Ui,
        desc::ComponentClassification::authoring(),
        // UICanvas functions without a transform (screen-space mode) and only
        // consumes one opportunistically in world-space mode, so it is `Any` and
        // may attach to a general node -- the spec precedent for this field.
        desc::ComponentDimension::Any,
    );
    component_descriptor.fields = vec![
        desc::FieldDescriptor::new(
            "Document",
            "Document",
            desc::FieldType::AssetRef { asset_type: None },
        ),
        desc::FieldDescriptor::new(
            "RenderMode",
            "Render Mode",
            desc::FieldType::Enum {
                variants: vec![
                    "ScreenSpaceOverlay".to_string(),
                    "ScreenSpaceCamera".to_string(),
                    "WorldSpace".to_string(),
                ],
            },
        ),
        desc::FieldDescriptor::new("SortOrder", "Sort Order", desc::FieldType::I32),
        desc::FieldDescriptor::new("PixelsPerUnit", "Pixels Per Unit", desc::FieldType::F32),
        desc::FieldDescriptor::new("WorldSize", "World Size", desc::FieldType::Vec2),
        desc::FieldDescriptor::new("DepthTest", "Depth Test", desc::FieldType::Bool),
        desc::FieldDescriptor::new("FaceCamera", "Face Camera", desc::FieldType::Bool),
    ];

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "UICanvas",
        component_descriptor,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}
