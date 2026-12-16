use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_api_desc::{
    self as desc, ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension, DescriptorKey,
    DescriptorRef, FieldType,
};
use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_node::node_component::equivalence::descriptor_report;
use acacia_node::{EditorIcons, NodeComponent, NodeComponentRegistry, NodePlugin, load_node, save_world_node};
use acacia_ui_core::CompiledUIDocument;
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, TextRenderer, UICanvas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowId, Windows};
use std::path::Path;

use crate::{UIPlugin, register_text_renderer_descriptor, register_ui_canvas_descriptor};

fn expected_ui_canvas_descriptor() -> ComponentDescriptor {
    let key = DescriptorKey::new("acacia.ui.Canvas").unwrap();
    let mut descriptor = ComponentDescriptor::new(key, "UICanvas", ComponentDimension::Any)
        .with_authoring("UI Canvas", ComponentCategory::UI, ComponentClassification::default())
        .with_icon(EditorIcons::RECTANGLE_GROUP);
    descriptor.fields = vec![
        desc::field_descriptor!("Document", "Document", FieldType::AssetRef { asset_type: None }),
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
        desc::field_descriptor!("TargetWindow", "Target Window", FieldType::U64),
        desc::field_descriptor!("SortLayer", "Sort Layer", FieldType::U32),
        desc::field_descriptor!("SortOrder", "Sort Order", FieldType::I32),
        desc::field_descriptor!("TargetCamera", "Target Camera", FieldType::EntityRef),
        desc::field_descriptor!("WorldPlacement", "World Placement", FieldType::EntityRef),
        desc::field_descriptor!("ReferenceResolution", "Reference Resolution", FieldType::Vec2),
        desc::field_descriptor!(
            "ScreenMatchMode",
            "Screen Match Mode",
            desc::enum_field_type!(vec![
                "MatchWidthOrHeight".to_string(),
                "Expand".to_string(),
                "Shrink".to_string(),
            ]),
        ),
        desc::field_descriptor!("MatchWidthOrHeight", "Match Width Or Height", FieldType::F32),
        desc::field_descriptor!("PixelsPerUnit", "Pixels Per Unit", FieldType::F32),
        desc::field_descriptor!("WorldSize", "World Size", FieldType::Vec2),
        desc::field_descriptor!("DepthTest", "Depth Test", FieldType::Bool),
        desc::field_descriptor!("FaceCamera", "Face Camera", FieldType::Bool),
        desc::field_descriptor!("Clock", "Clock", FieldType::String),
    ];
    descriptor
}

fn expected_text_renderer_descriptor() -> ComponentDescriptor {
    let key = DescriptorKey::new("acacia.ui.TextRenderer").unwrap();
    let font_key = DescriptorKey::new("acacia.uitext.font").unwrap();
    let mut descriptor = ComponentDescriptor::new(key, "TextRenderer", ComponentDimension::Any)
        .with_authoring("World Text", ComponentCategory::UI, ComponentClassification::default())
        .with_icon(EditorIcons::DOCUMENT_TEXT);
    descriptor.fields = vec![
        desc::field_descriptor!("Text", "Text", FieldType::String),
        desc::field_descriptor!(
            "Font",
            "Font",
            FieldType::AssetRef {
                asset_type: Some(DescriptorRef::new(font_key)),
            },
        ),
        desc::field_descriptor!("FontSize", "Font Size", FieldType::F32),
        desc::field_descriptor!("Color", "Color", FieldType::Color),
        desc::field_descriptor!("SortLayer", "Sort Layer", FieldType::U32),
        desc::field_descriptor!("SortOrder", "Sort Order", FieldType::I32),
        desc::field_descriptor!("Visible", "Visible", FieldType::Bool),
        desc::field_descriptor!("PixelsPerUnit", "Pixels Per Unit", FieldType::F32),
        desc::field_descriptor!("MaxWidth", "Max Width", FieldType::F32),
    ];
    descriptor
}

fn sample_canvas() -> UICanvas {
    UICanvas {
        document_id: Handle::<CompiledUIDocument>::new(AssetId::NIL),
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 3,
        target_camera: None,
        world_placement: None,
        reference_resolution: [1280.0, 720.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        clock: None,
    }
}

fn collect_rust_sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) == Some("tests") {
                continue;
            }
            collect_rust_sources(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_hand_written_ui_component_serializers_remain() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(!crate_dir.join("src/canvas_serde.rs").exists());
    assert!(!crate_dir.join("src/text_renderer_descriptor.rs").exists());

    let crates_root = crate_dir.parent().expect("crates dir should exist");
    let mut ui_sources = Vec::new();
    for entry in std::fs::read_dir(crates_root).unwrap().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "acacia-ui" || name.starts_with("acacia-ui-") {
            collect_rust_sources(&entry.path().join("src"), &mut ui_sources);
        }
    }
    assert!(!ui_sources.is_empty());
    for source_path in ui_sources {
        let content = std::fs::read_to_string(&source_path).unwrap();
        assert!(
            !content.contains("ComponentDescriptor::new")
                && !content.contains("NodeComponentDescriptor::with_component_descriptor"),
            "hand-written UI component serializer found in {}",
            source_path.display()
        );
    }
}

#[test]
fn ui_node_component_descriptors_match_expected_contracts() {
    let mut registry = NodeComponentRegistry::new();
    register_ui_canvas_descriptor(&mut registry);
    register_text_renderer_descriptor(&mut registry);

    let canvas_reg = registry.get_by_name("UICanvas").unwrap();
    let expected_canvas = expected_ui_canvas_descriptor();
    assert!(canvas_reg.component_descriptor.validate().is_ok());
    assert_eq!(
        descriptor_report(&canvas_reg.component_descriptor),
        descriptor_report(&expected_canvas)
    );
    assert_eq!(
        canvas_reg.component_descriptor.icon.as_deref(),
        Some(EditorIcons::RECTANGLE_GROUP)
    );
    assert!(canvas_reg.serialize_fn.is_some());
    assert!(canvas_reg.default_fn.is_some());
    assert_eq!(
        descriptor_report(&UICanvas::node_component_registration().component_descriptor),
        descriptor_report(&expected_canvas)
    );

    let default_canvas = UICanvas::decode_component(&canvas_reg.default_fn.as_ref().unwrap()().unwrap()).unwrap();
    assert_eq!(default_canvas.mode, RenderMode::ScreenSpaceOverlay);
    assert_eq!(default_canvas.scale_mode, CanvasScaleMode::ConstantPixelSize);
    assert_eq!(default_canvas.target_window, PRIMARY_WINDOW_ID);
    assert_eq!(default_canvas.reference_resolution, [960.0, 540.0]);
    assert_eq!(
        default_canvas.screen_match_mode,
        CanvasScreenMatchMode::MatchWidthOrHeight
    );
    assert_eq!(default_canvas.match_width_or_height, 0.5);
    assert_eq!(default_canvas.pixels_per_unit, 100.0);
    assert_eq!(default_canvas.world_size, [1.0, 1.0]);
    assert!(default_canvas.depth_test);
    assert!(!default_canvas.face_camera);

    let text_reg = registry.get_by_name("TextRenderer").unwrap();
    let expected_text = expected_text_renderer_descriptor();
    assert!(text_reg.component_descriptor.validate().is_ok());
    assert_eq!(
        descriptor_report(&text_reg.component_descriptor),
        descriptor_report(&expected_text)
    );
    assert_eq!(
        text_reg.component_descriptor.icon.as_deref(),
        Some(EditorIcons::DOCUMENT_TEXT)
    );
    assert!(text_reg.serialize_fn.is_some());
    assert!(text_reg.default_fn.is_some());
    let default_text = TextRenderer::decode_component(&text_reg.default_fn.as_ref().unwrap()().unwrap()).unwrap();
    assert_eq!(default_text, TextRenderer::default());
}

#[test]
fn ui_canvas_validation_rejects_invalid_values_without_mutating_existing() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);
    app.world.insert_resource(Windows::default());

    let entity = app.world.spawn();
    app.world.add_component(entity, sample_canvas());

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let base_table = match (descriptor.serialize_fn.as_ref().unwrap())(&app.world, entity)
        .unwrap()
        .unwrap()
    {
        Value::Table(table) => table,
        other => panic!("expected table, got {other:?}"),
    };

    let mut invalid_cases: Vec<Value> = vec![Value::Integer(42)];
    let mut mutate = |key: &str, value: Value| {
        let mut table = base_table.clone();
        table.insert(key.to_string(), value);
        invalid_cases.push(Value::Table(table));
    };
    mutate("Document", Value::String("not-a-uuid".to_string()));
    mutate("RenderMode", Value::String("InvalidMode".to_string()));
    mutate("ScaleMode", Value::String("InvalidScale".to_string()));
    mutate("ScreenMatchMode", Value::String("InvalidMatch".to_string()));
    mutate("TargetWindow", Value::Integer(-1));
    mutate("TargetWindow", Value::Integer(WindowId(99).0 as i64));
    mutate("TargetCamera", Value::String("bad-uuid".to_string()));
    mutate("TargetCamera", Value::String(uuid::Uuid::new_v4().to_string()));
    mutate("WorldPlacement", Value::String("bad-uuid".to_string()));
    mutate(
        "ReferenceResolution",
        Value::Array(vec![Value::Float(0.0), Value::Float(540.0)]),
    );
    mutate(
        "ReferenceResolution",
        Value::Array(vec![Value::Float(960.0), Value::Float(f64::NAN)]),
    );
    mutate("ReferenceResolution", Value::Array(vec![Value::Float(960.0)]));
    mutate("MatchWidthOrHeight", Value::Float(-0.1));
    mutate("MatchWidthOrHeight", Value::Float(1.2));
    mutate("MatchWidthOrHeight", Value::Float(f64::NAN));
    mutate("PixelsPerUnit", Value::Float(0.0));
    mutate("PixelsPerUnit", Value::Float(f64::INFINITY));
    mutate("WorldSize", Value::Array(vec![Value::Float(1.0), Value::Float(-2.0)]));

    for invalid in invalid_cases {
        assert!(
            (descriptor.deserialize_fn)(&mut app.world, entity, &invalid).is_err(),
            "expected UICanvas rejection for {invalid:?}"
        );
        let kept = app.world.get_component::<UICanvas>(entity).unwrap();
        assert_eq!(kept.sort_order, 3);
        assert_eq!(kept.reference_resolution, [1280.0, 720.0]);
    }
}

#[test]
fn text_renderer_validation_rejects_invalid_values_without_mutating_existing() {
    let mut registry = NodeComponentRegistry::new();
    register_text_renderer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("TextRenderer").unwrap();

    let mut world = acacia_ecs::World::new();
    world.register_component::<TextRenderer>("TextRenderer");
    let entity = world.spawn();
    let initial = TextRenderer {
        text: "Preserved".to_string(),
        font: AssetId::new(),
        font_size: 32.0,
        color: acacia_core::Color::new(0.25, 0.5, 0.75, 1.0),
        sort_layer: 1,
        sort_order: 5,
        visible: true,
        pixels_per_unit: 80.0,
        max_width: 4.0,
    };
    world.add_component(entity, initial.clone());

    let base_table = match initial.encode_component() {
        Value::Table(table) => table,
        other => panic!("expected table, got {other:?}"),
    };
    let mut invalid_cases = Vec::new();
    let mut mutate = |key: &str, value: Value| {
        let mut table = base_table.clone();
        table.insert(key.to_string(), value);
        invalid_cases.push(Value::Table(table));
    };
    mutate("Font", Value::String("not-a-uuid".to_string()));
    mutate("FontSize", Value::Float(0.0));
    mutate("FontSize", Value::Float(f64::NAN));
    mutate("PixelsPerUnit", Value::Float(-1.0));
    mutate("MaxWidth", Value::Float(-0.25));
    mutate("MaxWidth", Value::Float(f64::INFINITY));
    mutate(
        "Color",
        Value::Array(vec![Value::Float(1.0), Value::Float(1.0), Value::Float(1.0)]),
    );
    mutate(
        "Color",
        Value::Array(vec![
            Value::Float(1.5),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(1.0),
        ]),
    );
    mutate(
        "Color",
        Value::Array(vec![
            Value::Float(-0.1),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(1.0),
        ]),
    );

    for invalid in invalid_cases {
        assert!(
            (descriptor.deserialize_fn)(&mut world, entity, &invalid).is_err(),
            "expected TextRenderer rejection for {invalid:?}"
        );
        assert_eq!(*world.get_component::<TextRenderer>(entity).unwrap(), initial);
    }

    let empty = Value::Table(Table::new());
    (descriptor.deserialize_fn)(&mut world, entity, &empty).unwrap();
    assert_eq!(
        *world.get_component::<TextRenderer>(entity).unwrap(),
        TextRenderer::default()
    );
}

#[test]
fn saved_acacia_scenes_with_ui_components_load_cleanly() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();

    let crates_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for scene_rel in [
        "acacia-editor-app/assets/worlds/main.acacia",
        "acacia-launcher-app/assets/worlds/main.acacia",
    ] {
        let scene_path = crates_root.join(scene_rel);
        let raw = std::fs::read_to_string(&scene_path).unwrap();
        let without_scripts = raw.split("\n[node.scripts").next().unwrap();
        let mut world_app = App::new();
        world_app.add_plugin(NodePlugin);
        world_app.add_plugin(UIPlugin);
        let loaded = load_node(&mut world_app.world, &registry, without_scripts)
            .unwrap_or_else(|error| panic!("failed to load {scene_rel}: {error}"));
        let canvas = world_app
            .world
            .get_component::<UICanvas>(loaded.all_entities[0])
            .expect("main.acacia should hydrate UICanvas");
        assert_eq!(canvas.mode, RenderMode::ScreenSpaceOverlay);
        assert!(!canvas.depth_test);
    }

    let doc_id = uuid::Uuid::new_v4();
    let font_id = uuid::Uuid::new_v4();
    let scene_toml = format!(
        r#"[node_file]
id = "{}"
name = "ui_scene"
format_version = {NODE_FORMAT}

[[node]]
id = "{}"
name = "HudCanvas"
dimension = "general"

[node.components.UICanvas]
Document = "{doc_id}"
RenderMode = "ScreenSpaceOverlay"
ScaleMode = "ScaleWithScreenSize"
ReferenceResolution = [1920, 1080]
MatchWidthOrHeight = 1.0

[[node]]
id = "{}"
name = "WorldTitle"
dimension = "general"

[node.components.TextRenderer]
Text = "Acacia UI"
Font = "{font_id}"
FontSize = 36
Color = [0.5, 0.75, 1.0, 0.9]
SortLayer = 2
SortOrder = -2
Visible = false
PixelsPerUnit = 50
MaxWidth = 12.5
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    );

    let loaded = load_node(&mut app.world, &registry, &scene_toml).expect("authored .acacia scene should load");
    {
        let canvas = app.world.get_component::<UICanvas>(loaded.all_entities[0]).unwrap();
        assert_eq!(canvas.document_id.id().value(), doc_id);
        assert_eq!(canvas.scale_mode, CanvasScaleMode::ScaleWithScreenSize);
        assert_eq!(canvas.reference_resolution, [1920.0, 1080.0]);
        assert_eq!(canvas.match_width_or_height, 1.0);
        assert!(canvas.depth_test);
    }

    let text = app
        .world
        .get_component::<TextRenderer>(loaded.all_entities[1])
        .unwrap()
        .clone();
    assert_eq!(text.text, "Acacia UI");
    assert_eq!(text.font.value(), font_id);
    assert_eq!(text.font_size, 36.0);
    assert_eq!(text.color, acacia_core::Color::new(0.5, 0.75, 1.0, 0.9));
    assert_eq!(text.sort_layer, 2);
    assert_eq!(text.sort_order, -2);
    assert!(!text.visible);
    assert_eq!(text.pixels_per_unit, 50.0);
    assert_eq!(text.max_width, 12.5);

    let saved = {
        app.world.insert_resource(registry);
        save_world_node(&app.world, uuid::Uuid::new_v4(), "resaved", &loaded.all_entities).unwrap()
    };
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let resaved_toml = acacia_node::to_toml_string(&saved).unwrap();
    let mut roundtrip_app = App::new();
    roundtrip_app.add_plugin(NodePlugin);
    roundtrip_app.add_plugin(UIPlugin);
    let reloaded = load_node(&mut roundtrip_app.world, &registry, &resaved_toml).unwrap();
    assert_eq!(
        *roundtrip_app
            .world
            .get_component::<TextRenderer>(reloaded.all_entities[1])
            .unwrap(),
        text
    );
}
