use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetRef, Vector2};
use acacia_ecs::World;

#[test]
fn descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_renderer_descriptor(&mut registry);

    let sprite_id = AssetId::new();
    let material_id = AssetId::new();
    let e = world.spawn();
    let r = crate::engine::sprite_renderer_from_handle(Handle::<Sprite>::new(sprite_id))
        .with_color(acacia_core::Color::new(0.25, 0.5, 0.75, 0.8))
        .with_flip(true, false)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(-3))
        .with_pivot_mode(crate::renderer::PivotMode::Override(Vector2::new(0.1, 0.9)))
        .with_draw_mode(SpriteDrawMode::Tiled)
        .with_size(Vector2::new(3.5, 2.25))
        .expect("valid size")
        .with_filter_mode(Some(FilterMode::Linear))
        .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask)
        .with_material(Some(AssetRef::new(material_id)));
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
    assert_eq!(r2.draw_mode(), SpriteDrawMode::Tiled);
    assert_eq!(r2.size(), Vector2::new(3.5, 2.25));
    assert_eq!(r2.filter_mode(), Some(FilterMode::Linear));
    assert_eq!(r2.mask_interaction(), SpriteMaskInteraction::VisibleInsideMask);
    assert_eq!(r2.material().map(|material| material.id()), Some(material_id));
}

#[test]
fn missing_new_keys_default_and_invalid_values_error() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_renderer_descriptor(&mut registry);
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();

    // Missing keys default cleanly.
    let e = world.spawn();
    let empty = acacia_binary::Value::Table(acacia_binary::Table::new());
    (d.deserialize_fn)(&mut world, e, &empty).expect("empty table deserializes with defaults");
    let r = world.get_component::<SpriteRenderer>(e).unwrap();
    assert_eq!(r.draw_mode(), SpriteDrawMode::Simple);
    assert_eq!(r.size(), Vector2::ONE);
    assert_eq!(r.filter_mode(), None);
    assert_eq!(r.mask_interaction(), SpriteMaskInteraction::None);
    assert!(r.material().is_none());
    drop(r);

    // Invalid DrawMode string.
    let mut bad_mode = acacia_binary::Table::new();
    bad_mode.insert("DrawMode".into(), acacia_binary::Value::String("Unknown".into()));
    let e_bad = world.spawn();
    assert!(matches!(
        (d.deserialize_fn)(&mut world, e_bad, &acacia_binary::Value::Table(bad_mode)),
        Err(NodeError::ComponentDeserialize { .. })
    ));

    // Invalid FilterMode string.
    let mut bad_filter = acacia_binary::Table::new();
    bad_filter.insert("FilterMode".into(), acacia_binary::Value::String("Trilinear".into()));
    assert!(matches!(
        (d.deserialize_fn)(&mut world, e_bad, &acacia_binary::Value::Table(bad_filter)),
        Err(NodeError::ComponentDeserialize { .. })
    ));

    // Invalid MaskInteraction string.
    let mut bad_mask = acacia_binary::Table::new();
    bad_mask.insert(
        "MaskInteraction".into(),
        acacia_binary::Value::String("HalfMasked".into()),
    );
    assert!(matches!(
        (d.deserialize_fn)(&mut world, e_bad, &acacia_binary::Value::Table(bad_mask)),
        Err(NodeError::ComponentDeserialize { .. })
    ));

    // Negative and non-finite sizes fail deserialization.
    for (key, value) in [
        ("SizeX", -1.0_f64),
        ("SizeY", -0.5_f64),
        ("SizeX", f64::NAN),
        ("SizeY", f64::INFINITY),
    ] {
        let mut bad_size = acacia_binary::Table::new();
        bad_size.insert(key.into(), acacia_binary::Value::Float(value));
        assert!(
            matches!(
                (d.deserialize_fn)(&mut world, e_bad, &acacia_binary::Value::Table(bad_size)),
                Err(NodeError::ComponentDeserialize { .. })
            ),
            "expected deserialize error for {key}={value}"
        );
    }

    // default_fn carries the expected defaults.
    let defaults = (d.default_fn.as_ref().unwrap())().unwrap();
    let table = defaults.as_table().unwrap();
    assert_eq!(table.get("DrawMode").and_then(|v| v.as_str()), Some("Simple"));
    assert_eq!(table.get("SizeX").and_then(|v| v.as_float()), Some(1.0));
    assert_eq!(table.get("SizeY").and_then(|v| v.as_float()), Some(1.0));
    assert_eq!(table.get("FilterMode").and_then(|v| v.as_str()), Some("Atlas"));
    assert_eq!(table.get("MaskInteraction").and_then(|v| v.as_str()), Some("None"));
    assert_eq!(
        table.get("Material").and_then(|v| v.as_str()),
        Some(AssetId::NIL.to_string().as_str())
    );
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
    table.insert("Material".into(), acacia_binary::Value::String(String::new()));
    let entity = world.spawn();
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    (d.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).expect("an empty sprite decodes");

    let renderer = world.get_component::<SpriteRenderer>(entity).unwrap();
    assert_eq!(renderer.sprite.id(), AssetId::NIL);
    assert!(renderer.material().is_none());
}
