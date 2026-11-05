use super::*;
use acacia_app::{App, Plugin};
use acacia_ui_paint::{UiDrawList, UiWorldSpaceDrawList};

mod scene_readiness;

fn frame(world: &mut acacia_ecs::World) {
    crate::systems::ui_font_asset_sync_system(world);
    crate::systems::ui_paint_system(world);
}

#[test]
fn standalone_text_changes_from_empty_without_a_document_and_retires_on_removal() {
    let mut app = App::new();
    crate::UiPlugin.build(&mut app);
    let entity = app.world.spawn();
    app.world.add_component(entity, TextRenderer::default());
    frame(&mut app.world);
    assert!(
        app.world
            .resource::<UiWorldSpaceDrawList>()
            .entries
            .is_empty()
    );
    {
        let renderer = app.world.get_component_mut::<TextRenderer>(entity).unwrap();
        renderer.text = "120".into();
        renderer.color = [1.0, 0.0, 0.0, 0.5];
    }
    frame(&mut app.world);
    assert_eq!(app.world.resource::<UiDrawList>().text_instances.len(), 3);
    assert!(
        app.world
            .resource::<UiDrawList>()
            .text_instances
            .iter()
            .all(|glyph| glyph.color == [1.0, 0.0, 0.0, 0.5])
    );
    app.world
        .get_component_mut::<TextRenderer>(entity)
        .unwrap()
        .text = "1200".into();
    frame(&mut app.world);
    assert_eq!(app.world.resource::<UiDrawList>().text_instances.len(), 4);
    app.world.set_active(entity, false);
    frame(&mut app.world);
    assert!(app.world.resource::<UiDrawList>().text_instances.is_empty());
    app.world.set_active(entity, true);
    frame(&mut app.world);
    assert_eq!(app.world.resource::<UiDrawList>().text_instances.len(), 4);
    app.world
        .get_component_mut::<TextRenderer>(entity)
        .unwrap()
        .visible = false;
    frame(&mut app.world);
    assert!(app.world.resource::<UiDrawList>().text_instances.is_empty());
    app.world.remove_component::<TextRenderer>(entity);
    frame(&mut app.world);
    assert!(
        app.world
            .resource::<UiWorldSpaceDrawList>()
            .entries
            .is_empty()
    );
}

#[test]
fn standalone_text_wraps_and_sorts_in_the_world_ui_layer() {
    let mut app = App::new();
    crate::UiPlugin.build(&mut app);
    let front = app.world.spawn();
    let back = app.world.spawn();
    app.world.add_component(
        front,
        TextRenderer {
            text: "one two three".into(),
            max_width: 0.5,
            sorting_order: 10,
            ..Default::default()
        },
    );
    app.world.add_component(
        back,
        TextRenderer {
            text: "back".into(),
            sorting_order: -10,
            ..Default::default()
        },
    );
    frame(&mut app.world);
    let entries = &app.world.resource::<UiWorldSpaceDrawList>().entries;
    assert_eq!(entries.len(), 2);
    assert_eq!([entries[0].entity, entries[1].entity], [back, front]);
    assert!(entries[1].layout_size[1] > 48.0);
    assert_eq!(entries[1].world_size[1], entries[1].layout_size[1] / 100.0);
}

#[test]
fn assigned_font_is_registered_through_the_same_ui_font_store() {
    let mut app = App::new();
    crate::UiPlugin.build(&mut app);
    let font_id = AssetId::new();
    let bytes = include_bytes!("../../../../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf");
    app.world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui_text::Font>(font_id, bytes);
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
    assert!(
        app.world
            .resource::<crate::canvas_state::UiFontAssets>()
            .registered
            .contains_key(&font_id)
    );
    assert!(!app.world.resource::<UiDrawList>().text_instances.is_empty());
}

#[test]
fn changing_typed_font_between_real_faces_changes_the_world_glyphs() {
    let mut app = App::new();
    crate::UiPlugin.build(&mut app);
    let server = app.world.resource::<acacia_loader::AssetServer>();
    let regular = server.load_from_bytes::<acacia_ui_text::Font>(
        AssetId::new(),
        include_bytes!(
            "../../../../acacia-ui-text/src/tests/fixtures/font-face/NotoSerif-Regular.ttf"
        ),
    );
    let bold_italic = server.load_from_bytes::<acacia_ui_text::Font>(
        AssetId::new(),
        include_bytes!(
            "../../../../acacia-ui-text/src/tests/fixtures/font-face/NotoSerif-BoldItalic.ttf"
        ),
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
        app.world
            .get_component_mut::<TextRenderer>(entity)
            .unwrap()
            .font = font;
        frame(&mut app.world);
        let glyphs: Vec<_> = app
            .world
            .resource::<UiDrawList>()
            .text_instances
            .iter()
            .map(|glyph| (glyph.uv_min, glyph.uv_max, glyph.size))
            .collect();
        assert_eq!(glyphs.len(), 2);
        draws.push(glyphs);
    }
    assert_ne!(
        draws[0], draws[1],
        "the selected face must change the glyph bitmaps"
    );
    assert_eq!(
        draws[0], draws[2],
        "switching back must reuse the regular face"
    );
}

#[test]
fn authoring_round_trip_and_invalid_settings_share_component_validation() {
    let original = TextRenderer {
        text: "42\nReady".into(),
        color: [0.2, 0.3, 0.4, 0.5],
        max_width: 3.0,
        ..Default::default()
    };
    let value = acacia_binary::to_value(&original).unwrap();
    let decoded: TextRenderer = acacia_binary::from_value(value).unwrap();
    assert_eq!(decoded, original);
    assert!(decoded.validate().is_ok());
    assert!(
        TextRenderer {
            pixels_per_unit: 0.0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextRenderer {
            font_size: f32::NAN,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextRenderer {
            max_width: -1.0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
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
    assert_eq!(
        *world.get_component::<TextRenderer>(entity).unwrap(),
        authored
    );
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
    assert!(
        matches!(&font_field.ty, acacia_api_desc::FieldType::AssetRef { asset_type: Some(reference) } if reference.key.as_str() == "acacia.uitext.font")
    );
    let invalid = acacia_binary::to_value(TextRenderer {
        pixels_per_unit: 0.0,
        ..Default::default()
    })
    .unwrap();
    assert!((descriptor.deserialize_fn)(&mut world, entity, &invalid).is_err());
    assert_eq!(
        *world.get_component::<TextRenderer>(entity).unwrap(),
        authored
    );
}
