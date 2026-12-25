use super::*;
use acacia_app::{App, Plugin, SortLayer, SortOrder};
use acacia_core::AssetId;

use crate::RenderCorePlugin;
use crate::world_text::{FontAssets, WorldTextDrawList, font_asset_sync_system, world_text_prepare_system};

mod scene_readiness;

fn frame(world: &mut acacia_ecs::World) {
    font_asset_sync_system(world);
    world_text_prepare_system(world);
}

#[test]
fn standalone_text_changes_from_empty_without_ui_and_retires_on_removal() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let entity = app.world.spawn();
    app.world.add_component(entity, TextRenderer::default());
    frame(&mut app.world);
    assert!(app.world.resource::<WorldTextDrawList>().entries.is_empty());
    {
        let mut renderer = app.world.get_component_mut::<TextRenderer>(entity).unwrap();
        renderer.text = "120".into();
        renderer.color = acacia_core::Color::new(1.0, 0.0, 0.0, 0.5);
    }
    frame(&mut app.world);
    assert_eq!(app.world.resource::<WorldTextDrawList>().instances.len(), 3);
    assert!(
        app.world
            .resource::<WorldTextDrawList>()
            .instances
            .iter()
            .all(|glyph| glyph.color == [1.0, 0.0, 0.0, 0.5])
    );
    app.world.get_component_mut::<TextRenderer>(entity).unwrap().text = "1200".into();
    frame(&mut app.world);
    assert_eq!(app.world.resource::<WorldTextDrawList>().instances.len(), 4);
    app.world.set_active(entity, false);
    frame(&mut app.world);
    assert!(app.world.resource::<WorldTextDrawList>().instances.is_empty());
    app.world.set_active(entity, true);
    frame(&mut app.world);
    assert_eq!(app.world.resource::<WorldTextDrawList>().instances.len(), 4);
    app.world.get_component_mut::<TextRenderer>(entity).unwrap().visible = false;
    frame(&mut app.world);
    assert!(app.world.resource::<WorldTextDrawList>().instances.is_empty());
    app.world.remove_component::<TextRenderer>(entity);
    frame(&mut app.world);
    assert!(app.world.resource::<WorldTextDrawList>().entries.is_empty());
}

#[test]
fn standalone_text_wraps_and_sorts_in_the_world_text_layer() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let front = app.world.spawn();
    let back = app.world.spawn();
    app.world.add_component(
        front,
        TextRenderer {
            text: "one two three".into(),
            max_width: 0.5,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(10),
            ..Default::default()
        },
    );
    app.world.add_component(
        back,
        TextRenderer {
            text: "back".into(),
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(-10),
            ..Default::default()
        },
    );
    frame(&mut app.world);
    let entries = &app.world.resource::<WorldTextDrawList>().entries;
    assert_eq!(entries.len(), 2);
    assert_eq!([entries[0].entity, entries[1].entity], [back, front]);
    assert!(entries[1].layout_size[1] > 48.0);
    assert_eq!(entries[1].world_size[1], entries[1].layout_size[1] / 100.0);
}

#[test]
fn assigned_font_is_registered_through_font_assets() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let font_id = AssetId::new();
    let bytes = include_bytes!("../../../../acacia-text/fonts/JetBrainsMono-Regular.ttf");
    app.world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_text::Font>(font_id, bytes);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        TextRenderer {
            text: "Score 42".into(),
            font: font_id,
            ..Default::default()
        },
    );
    frame(&mut app.world);
    assert!(app.world.resource::<FontAssets>().registered.contains(&font_id));
    assert!(!app.world.resource::<WorldTextDrawList>().instances.is_empty());
}

#[test]
fn changing_typed_font_between_real_faces_changes_the_world_glyphs() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let server = app.world.resource::<acacia_loader::AssetServer>();
    let regular = server.load_from_bytes::<acacia_text::Font>(
        AssetId::new(),
        include_bytes!("../../../../acacia-text/src/tests/fixtures/font-face/NotoSerif-Regular.ttf"),
    );
    let bold_italic = server.load_from_bytes::<acacia_text::Font>(
        AssetId::new(),
        include_bytes!("../../../../acacia-text/src/tests/fixtures/font-face/NotoSerif-BoldItalic.ttf"),
    );
    drop(server);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        TextRenderer {
            text: "Ag".into(),
            font: regular.id(),
            ..Default::default()
        },
    );
    let mut draws = Vec::new();
    for font in [regular.id(), bold_italic.id(), regular.id()] {
        app.world.get_component_mut::<TextRenderer>(entity).unwrap().font = font;
        frame(&mut app.world);
        let glyphs: Vec<_> = app
            .world
            .resource::<WorldTextDrawList>()
            .instances
            .iter()
            .map(|glyph| (glyph.uv_min, glyph.uv_max, glyph.size))
            .collect();
        assert_eq!(glyphs.len(), 2);
        draws.push(glyphs);
    }
    assert_ne!(draws[0], draws[1], "the selected face must change the glyph bitmaps");
    assert_eq!(draws[0], draws[2], "switching back must reuse the regular face");
}

#[test]
fn authored_text_descriptor_hydrates_and_saves_a_typed_font_reference() {
    let mut registry = acacia_node::NodeComponentRegistry::new();
    register_text_renderer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("TextRenderer").unwrap();
    assert!(descriptor.component_descriptor.validate().is_ok());
    let font = AssetId::new();
    let authored = TextRenderer {
        text: "Score 42".into(),
        font,
        ..Default::default()
    };
    let value = acacia_binary::to_value(&authored).unwrap();
    let mut world = acacia_ecs::World::new();
    world.register_component::<TextRenderer>("TextRenderer");
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value).unwrap();
    assert_eq!(*world.get_component::<TextRenderer>(entity).unwrap(), authored);
    let saved = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    assert_eq!(saved, value);
    let font_field = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "Font")
        .unwrap();
    assert!(matches!(
        &font_field.ty,
        acacia_api_desc::FieldType::AssetRef {
            asset_type: Some(reference)
        } if reference.key.as_str() == "acacia.text.font"
    ));
    let invalid = acacia_binary::to_value(TextRenderer {
        pixels_per_unit: 0.0,
        ..Default::default()
    })
    .unwrap();
    assert!((descriptor.deserialize_fn)(&mut world, entity, &invalid).is_err());
    assert_eq!(*world.get_component::<TextRenderer>(entity).unwrap(), authored);
}

#[test]
fn world_glyphs_of_different_heights_stand_on_one_baseline() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let label = app.world.spawn();
    app.world.add_component(
        label,
        TextRenderer {
            text: "Early".to_string(),
            font_size: 24.0,
            ..Default::default()
        },
    );
    frame(&mut app.world);
    let list = app.world.resource::<WorldTextDrawList>();
    assert_eq!(list.entries.len(), 1);
    let glyphs = &list.instances;
    assert_eq!(glyphs.len(), 5, "one quad per letter: {glyphs:?}");
    let top = |index: usize| glyphs[index].position[1];
    let bottom = |index: usize| top(index) + glyphs[index].size[1];
    for letter in [1, 2, 3] {
        assert!(
            (bottom(letter) - bottom(0)).abs() <= 1.0,
            "letter {letter} ends at {}, the E at {}",
            bottom(letter),
            bottom(0)
        );
    }
    assert!(bottom(4) > bottom(0) + 2.0, "the y hangs below the line: {glyphs:?}");
    assert!(top(1) > top(0) + 2.0, "the a starts below the top of the E: {glyphs:?}");
}

#[test]
fn a_repeated_world_glyph_is_drawn_one_advance_further_on() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    let label = app.world.spawn();
    app.world.add_component(
        label,
        TextRenderer {
            text: "EE".to_string(),
            font_size: 24.0,
            ..Default::default()
        },
    );
    frame(&mut app.world);
    let list = app.world.resource::<WorldTextDrawList>();
    let [first, second] = list.instances[..] else {
        panic!("one quad per letter: {:?}", list.instances);
    };
    assert_eq!(first.size, second.size, "the same bitmap twice");
    assert_eq!(first.position[1], second.position[1], "on the same line");
    let step = second.position[0] - first.position[0];
    let layout_width = list.entries[0].layout_size[0];
    assert!(
        (step - layout_width / 2.0).abs() < 0.5,
        "the second E is {step} on from the first along a line {layout_width} wide"
    );
}

#[test]
fn text_renderer_descriptor_contract_and_validation_preserve_existing_component() {
    use acacia_api_desc::{
        self as desc, ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
        DescriptorKey, DescriptorRef, FieldType,
    };
    use acacia_binary::{Table, Value};
    use acacia_node::node_component::equivalence::descriptor_report;
    use acacia_node::{EditorIcons, NodeComponent, NodeComponentRegistry};

    let mut registry = NodeComponentRegistry::new();
    register_text_renderer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("TextRenderer").unwrap();

    let key = DescriptorKey::new("acacia.render.TextRenderer").unwrap();
    let font_key = DescriptorKey::new("acacia.text.font").unwrap();
    let mut expected = ComponentDescriptor::new(key, "TextRenderer", ComponentDimension::Any)
        .with_authoring(
            "World Text",
            ComponentCategory::Rendering,
            ComponentClassification::default(),
        )
        .with_icon(EditorIcons::DOCUMENT_TEXT);
    expected.fields = vec![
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
        desc::field_descriptor!(
            "RasterMode",
            "Raster Mode",
            desc::enum_field_type!(vec!["Smooth".to_string(), "Sdf".to_string(), "Pixel".to_string(),]),
        ),
    ];
    assert_eq!(
        descriptor_report(&descriptor.component_descriptor),
        descriptor_report(&expected)
    );
    assert_eq!(
        descriptor.component_descriptor.icon.as_deref(),
        Some(EditorIcons::DOCUMENT_TEXT)
    );
    let default_text = TextRenderer::decode_component(&descriptor.default_fn.as_ref().unwrap()().unwrap()).unwrap();
    assert_eq!(default_text, TextRenderer::default());

    let mut world = acacia_ecs::World::new();
    world.register_component::<TextRenderer>("TextRenderer");
    let entity = world.spawn();
    let initial = TextRenderer {
        text: "Preserved".to_string(),
        font: AssetId::new(),
        font_size: 32.0,
        color: acacia_core::Color::new(0.25, 0.5, 0.75, 1.0),
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(5),
        visible: true,
        pixels_per_unit: 80.0,
        max_width: 4.0,
        raster_mode: acacia_text::GlyphRasterMode::Pixel,
    };
    world.add_component(entity, initial.clone());

    let Value::Table(base_table) = initial.encode_component() else {
        panic!("expected table");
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
    mutate("RasterMode", Value::String("Bicubic".to_string()));
    mutate("RasterMode", Value::Integer(2));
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
        assert!((descriptor.deserialize_fn)(&mut world, entity, &invalid).is_err());
        assert_eq!(*world.get_component::<TextRenderer>(entity).unwrap(), initial);
    }

    let empty = Value::Table(Table::new());
    (descriptor.deserialize_fn)(&mut world, entity, &empty).unwrap();
    assert_eq!(
        *world.get_component::<TextRenderer>(entity).unwrap(),
        TextRenderer::default()
    );
}
