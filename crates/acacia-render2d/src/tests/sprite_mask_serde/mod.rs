use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;

#[test]
fn descriptor_round_trips_and_validates_alpha_cutoff() {
    let mut world = World::new();
    world.register_component::<SpriteMask>("SpriteMask");
    let mut registry = NodeComponentRegistry::new();
    register_sprite_mask_descriptor(&mut registry);

    let sprite_id = AssetId::new();
    let entity = world.spawn();
    world.add_component(
        entity,
        crate::engine::sprite_mask_from_handle(Handle::new(sprite_id))
            .with_alpha_cutoff(0.25)
            .unwrap()
            .with_is_custom_range_active(true)
            .with_front_sort_layer(SortLayer::new(3))
            .with_front_sort_order(SortOrder::new(15))
            .with_back_sort_layer(SortLayer::new(1))
            .with_back_sort_order(SortOrder::new(-5)),
    );

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let mask = world.get_component::<SpriteMask>(loaded).unwrap();
    assert_eq!(mask.sprite().id(), sprite_id);
    assert!((mask.alpha_cutoff() - 0.25).abs() < 1e-6);
    assert!(mask.is_custom_range_active());
    assert_eq!(mask.front_sort_layer(), SortLayer::new(3));
    assert_eq!(mask.front_sort_order(), SortOrder::new(15));
    assert_eq!(mask.back_sort_layer(), SortLayer::new(1));
    assert_eq!(mask.back_sort_order(), SortOrder::new(-5));
    drop(mask);

    // Defaults on empty table.
    let empty_e = world.spawn();
    (d.deserialize_fn)(
        &mut world,
        empty_e,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .unwrap();
    let default_mask = world.get_component::<SpriteMask>(empty_e).unwrap();
    assert_eq!(default_mask.sprite().id(), AssetId::NIL);
    assert_eq!(default_mask.alpha_cutoff(), 0.5);
    assert!(!default_mask.is_custom_range_active());
    drop(default_mask);

    // Out-of-range and non-finite AlphaCutoff values must fail.
    for bad in [-0.01_f64, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut table = acacia_binary::Table::new();
        table.insert("AlphaCutoff".into(), acacia_binary::Value::Float(bad));
        let bad_e = world.spawn();
        assert!(
            matches!(
                (d.deserialize_fn)(&mut world, bad_e, &acacia_binary::Value::Table(table)),
                Err(NodeError::ComponentDeserialize { .. })
            ),
            "AlphaCutoff={bad} must fail deserialization"
        );
    }

    let defaults = (d.default_fn.as_ref().unwrap())().unwrap();
    let table = defaults.as_table().unwrap();
    assert_eq!(table.get("AlphaCutoff").and_then(|v| v.as_float()), Some(0.5));
    assert_eq!(table.get("IsCustomRangeActive").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(table.get("FrontSortLayer").and_then(|v| v.as_integer()), Some(0));
    assert_eq!(table.get("FrontSortOrder").and_then(|v| v.as_integer()), Some(0));
    assert_eq!(table.get("BackSortLayer").and_then(|v| v.as_integer()), Some(0));
    assert_eq!(table.get("BackSortOrder").and_then(|v| v.as_integer()), Some(0));
}
