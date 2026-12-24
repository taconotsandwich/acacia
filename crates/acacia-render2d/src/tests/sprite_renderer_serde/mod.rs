use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;

#[test]
fn descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_renderer_descriptor(&mut registry);

    let sprite_id = AssetId::new();
    let e = world.spawn();
    let r = SpriteRenderer::new(Handle::<Sprite>::new(sprite_id))
        .with_color(acacia_core::Color::new(0.25, 0.5, 0.75, 0.8))
        .with_flip(true, false)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(-3))
        .with_pivot(crate::renderer::PivotMode::Override(Vec2::new(0.1, 0.9)));
    world.add_component(e, r);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();

    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let r2 = world.get_component::<SpriteRenderer>(loaded).unwrap();
    assert_eq!(r2.sprite.id(), sprite_id);
    assert_eq!(r2.color, acacia_core::Color::new(0.25, 0.5, 0.75, 0.8));
    assert!(r2.flip_x());
    assert!(!r2.flip_y());
    assert_eq!(r2.sort_layer, SortLayer::new(2));
    assert_eq!(r2.sort_order, SortOrder::new(-3));
    assert!(!r2.flags.get(FLAG_USE_ASSET_PIVOT));
    assert!((r2.pivot.x - 0.1).abs() < 1e-5);
    assert!((r2.pivot.y - 0.9).abs() < 1e-5);
}

/// The editor's reference picker clears the sprite to the empty string, which
/// reads back as no sprite rather than as a malformed id.
#[test]
fn empty_sprite_reads_as_no_sprite() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_renderer_descriptor(&mut registry);

    let mut table = acacia_binary::Table::new();
    table.insert("Sprite".into(), acacia_binary::Value::String(String::new()));
    let entity = world.spawn();
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    (d.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).expect("an empty sprite decodes");

    let renderer = world.get_component::<SpriteRenderer>(entity).unwrap();
    assert_eq!(renderer.sprite.id(), AssetId::NIL);
}
