use acacia_app::{App, Plugin, SortOrder};
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::World;
use acacia_text::{FontSystem, GlyphAtlas, GlyphRasterMode};

use super::WorldTextShapes;
use crate::RenderCorePlugin;
use crate::world_text::{
    TextRenderer, WorldTextDrawEntry, WorldTextDrawList, WorldTextGpuInstance, font_asset_sync_system,
    world_text_prepare_system,
};

fn text_world() -> World {
    let mut world = World::new();
    world.register_component::<TextRenderer>("TextRenderer");
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world
}

fn plate(text: &str) -> TextRenderer {
    TextRenderer {
        text: text.into(),
        ..Default::default()
    }
}

fn shown(world: &mut World, renderer: TextRenderer) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, renderer);
    entity
}

fn shapings(world: &World) -> u64 {
    world.resource::<WorldTextShapes>().shapings()
}

/// What a prepared frame draws: its entries and the bytes of its glyph instances.
fn drawn(world: &World) -> (Vec<WorldTextDrawEntry>, Vec<u8>) {
    let list = world.resource::<WorldTextDrawList>();
    (list.entries.clone(), bytemuck::cast_slice(&list.instances).to_vec())
}

/// [`drawn`] without where the glyphs sit in the atlas, which the texts shown before decide.
fn placed((entries, mut instances): (Vec<WorldTextDrawEntry>, Vec<u8>)) -> (Vec<WorldTextDrawEntry>, Vec<u8>) {
    let uvs = std::mem::offset_of!(WorldTextGpuInstance, uv_min)..std::mem::offset_of!(WorldTextGpuInstance, color);
    for instance in instances.as_chunks_mut::<{ size_of::<WorldTextGpuInstance>() }>().0 {
        instance[uvs.clone()].fill(0);
    }
    (entries, instances)
}

/// What a world that never showed another text draws for `renderer`.
fn drawn_fresh(renderer: &TextRenderer) -> (Vec<WorldTextDrawEntry>, Vec<u8>) {
    let mut world = text_world();
    shown(&mut world, renderer.clone());
    world_text_prepare_system(&mut world);
    drawn(&world)
}

#[test]
fn text_that_did_not_change_is_shaped_once() {
    let mut world = text_world();
    shown(&mut world, plate("Guard 0001 (100/100)"));

    world_text_prepare_system(&mut world);
    let first = drawn(&world);
    world_text_prepare_system(&mut world);
    world_text_prepare_system(&mut world);

    assert_eq!(shapings(&world), 1);
    assert!(!first.1.is_empty());
    assert_eq!(drawn(&world), first);
}

#[test]
fn each_value_shaping_reads_shapes_the_text_again() {
    let mut world = text_world();
    let entity = shown(&mut world, plate("Guard post seven"));
    world_text_prepare_system(&mut world);
    let changes: [fn(&mut TextRenderer); 4] = [
        |renderer| renderer.text = "Guard post eight".into(),
        |renderer| renderer.font_size = 31.0,
        |renderer| renderer.max_width = 0.9,
        |renderer| renderer.pixels_per_unit = 60.0,
    ];

    for (index, change) in changes.into_iter().enumerate() {
        change(&mut world.get_component_mut::<TextRenderer>(entity).unwrap());
        world_text_prepare_system(&mut world);
        world_text_prepare_system(&mut world);

        assert_eq!(shapings(&world), index as u64 + 2, "change {index}");
        let renderer = TextRenderer::clone(&world.get_component::<TextRenderer>(entity).unwrap());
        assert_eq!(placed(drawn(&world)), placed(drawn_fresh(&renderer)), "change {index}");
    }
}

#[test]
fn values_shaping_does_not_read_keep_the_shape_and_still_reach_the_draw() {
    let mut world = text_world();
    let entity = shown(&mut world, plate("Guard post seven"));
    world_text_prepare_system(&mut world);
    let changes: [fn(&mut TextRenderer); 5] = [
        |renderer| renderer.color = Color::new(0.2, 0.4, 0.6, 0.8),
        |renderer| renderer.sort_order = SortOrder::new(7),
        |renderer| renderer.raster_mode = GlyphRasterMode::Smooth,
        |renderer| renderer.raster_mode = GlyphRasterMode::Pixel,
        |renderer| renderer.pixels_per_unit = 60.0,
    ];

    for (index, change) in changes.into_iter().enumerate() {
        change(&mut world.get_component_mut::<TextRenderer>(entity).unwrap());
        world_text_prepare_system(&mut world);

        assert_eq!(shapings(&world), 1, "change {index}");
        let renderer = TextRenderer::clone(&world.get_component::<TextRenderer>(entity).unwrap());
        assert_eq!(placed(drawn(&world)), placed(drawn_fresh(&renderer)), "change {index}");
    }
}

#[test]
fn another_font_asset_shapes_the_text_again() {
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
    let mut renderer = plate("Ag");
    renderer.font = regular.id();
    let entity = shown(&mut app.world, renderer.clone());
    renderer.font = bold_italic.id();
    shown(&mut app.world, renderer);
    let frame = |world: &mut World| {
        font_asset_sync_system(world);
        world_text_prepare_system(world);
    };
    frame(&mut app.world);
    frame(&mut app.world);
    let settled = shapings(&app.world);
    frame(&mut app.world);
    assert_eq!(shapings(&app.world), settled);

    app.world.get_component_mut::<TextRenderer>(entity).unwrap().font = bold_italic.id();
    frame(&mut app.world);
    frame(&mut app.world);

    assert_eq!(shapings(&app.world), settled + 1);
}

#[test]
fn changed_fonts_of_the_font_system_shape_every_text_again() {
    let mut world = text_world();
    shown(&mut world, plate("Guard"));
    shown(&mut world, plate("Gate"));
    world_text_prepare_system(&mut world);
    assert_eq!(shapings(&world), 2);
    let before = world.resource::<FontSystem>().revision();

    world.resource_mut::<FontSystem>().set_pending_fonts(true);
    world.resource_mut::<FontSystem>().set_pending_fonts(false);
    assert_ne!(world.resource::<FontSystem>().revision(), before);
    world_text_prepare_system(&mut world);
    world_text_prepare_system(&mut world);

    assert_eq!(shapings(&world), 4);
}

#[test]
fn emptied_atlas_is_filled_again_from_the_kept_shapes() {
    let mut world = text_world();
    let renderer = plate("Guard 0001 (100/100)");
    shown(&mut world, renderer.clone());
    world_text_prepare_system(&mut world);
    let glyphs = world.resource::<GlyphAtlas>().glyph_count();
    assert!(glyphs > 0);

    world.insert_resource(GlyphAtlas::new());
    assert_eq!(world.resource::<GlyphAtlas>().glyph_count(), 0);
    world_text_prepare_system(&mut world);

    assert_eq!(shapings(&world), 1);
    assert_eq!(world.resource::<GlyphAtlas>().glyph_count(), glyphs);
    assert_eq!(drawn(&world), drawn_fresh(&renderer));
}

#[test]
fn text_that_is_no_longer_shown_frees_its_shape() {
    let mut world = text_world();
    shown(&mut world, plate("Gate"));
    world_text_prepare_system(&mut world);

    for round in 0..10_000 {
        let entity = shown(&mut world, plate("Guard"));
        world_text_prepare_system(&mut world);
        assert_eq!(world.resource::<WorldTextShapes>().len(), 2, "round {round}");
        assert!(world.despawn(entity));
        world_text_prepare_system(&mut world);
        assert_eq!(world.resource::<WorldTextShapes>().len(), 1, "round {round}");
    }

    assert_eq!(shapings(&world), 10_001);
}

#[test]
fn hidden_text_frees_its_shape_and_is_shaped_when_shown_again() {
    let mut world = text_world();
    let entity = shown(&mut world, plate("Guard"));
    world_text_prepare_system(&mut world);

    world.get_component_mut::<TextRenderer>(entity).unwrap().visible = false;
    world_text_prepare_system(&mut world);
    assert_eq!(world.resource::<WorldTextShapes>().len(), 0);
    world.get_component_mut::<TextRenderer>(entity).unwrap().visible = true;
    world_text_prepare_system(&mut world);

    assert_eq!(shapings(&world), 2);
    assert_eq!(drawn(&world), drawn_fresh(&plate("Guard")));
}
