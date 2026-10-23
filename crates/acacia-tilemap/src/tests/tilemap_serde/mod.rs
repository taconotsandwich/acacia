use super::*;
use acacia_ecs::World;
use glam::IVec2;

#[test]
fn descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    let e = world.spawn();
    let m = Tilemap2D::empty(
        Handle::<Tileset>::new(tileset_id),
        Handle::<TileData>::new(tile_data_id),
        RectInt::new(IVec2::new(-4, 2), IVec2::new(64, 32)),
        2,
        -3,
    );
    world.add_component(e, m);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
        .unwrap()
        .unwrap();

    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
    assert_eq!(m2.tileset().id(), tileset_id);
    assert_eq!(m2.tile_data().id(), tile_data_id);
    // The bounds come from the tile data at hydration, not the node.
    assert_eq!(m2.cell_bounds(), RectInt::default());
    assert_eq!(m2.sort_layer, 2);
    assert_eq!(m2.sort_order, -3);
    assert!(m2.tiles().is_empty());
    // Default projection survives a round-trip.
    assert_eq!(m2.projection(), Projection::Orthogonal);
}

#[test]
fn projection_round_trips_orthogonal_and_isometric() {
    // Round-trip both Projection variants through serialize → deserialize.
    // The exercise also covers the canonical TOML string names so a
    // converter writing `Projection = "Isometric"` lands a working iso
    // tilemap.
    for variant in [Projection::Orthogonal, Projection::Isometric] {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let e = world.spawn();
        let m = Tilemap2D::empty(
            Handle::<Tileset>::new(AssetId::new()),
            Handle::<TileData>::new(AssetId::new()),
            RectInt::new(IVec2::ZERO, IVec2::new(8, 8)),
            0,
            0,
        )
        .with_projection(variant);
        world.add_component(e, m);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();

        // Confirm the TOML string carries the canonical variant name.
        let projection_str = v
            .as_table()
            .and_then(|t| t.get("Projection"))
            .and_then(|v| v.as_str())
            .expect("Projection field present as string");
        let expected_str = match variant {
            Projection::Orthogonal => "Orthogonal",
            Projection::Isometric => "Isometric",
        };
        assert_eq!(projection_str, expected_str);

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();
        let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
        assert_eq!(m2.projection(), variant);
    }
}

#[test]
fn projection_is_required() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    // The sole schema requires an explicit projection.
    let mut t = acacia_binary::Table::new();
    t.insert(
        "Tileset".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "TileData".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    let v = acacia_binary::Value::Table(t);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    let err = (d.deserialize_fn)(&mut world, e, &v).unwrap_err();
    assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
}

#[test]
fn projection_rejects_unknown_variant() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let mut t = acacia_binary::Table::new();
    t.insert(
        "Tileset".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "TileData".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "Projection".into(),
        acacia_binary::Value::String("Hexagonal".into()),
    );
    let v = acacia_binary::Value::Table(t);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    let err = (d.deserialize_fn)(&mut world, e, &v).unwrap_err();
    assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
}

#[test]
fn deserialize_with_missing_optional_fields_defaults_to_zero() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let mut t = acacia_binary::Table::new();
    t.insert(
        "Tileset".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "TileData".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "Projection".into(),
        acacia_binary::Value::String("Orthogonal".into()),
    );
    // SortLayer/SortOrder omitted — should default to 0.
    let v = acacia_binary::Value::Table(t);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    (d.deserialize_fn)(&mut world, e, &v).unwrap();

    let m = world.get_component::<Tilemap2D>(e).unwrap();
    assert_eq!(m.cell_bounds(), RectInt::default());
    assert_eq!(m.sort_layer, 0);
    assert_eq!(m.sort_order, 0);
    assert!(m.tiles().is_empty());
}

#[test]
fn deserialize_rejects_non_table_value() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    let err = (d.deserialize_fn)(&mut world, e, &acacia_binary::Value::Integer(7)).unwrap_err();
    assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
}

#[test]
fn deserialize_from_canonical_toml_text() {
    // Parses the exact TOML schema documented in this module's header
    // comment from a literal string, then runs the descriptor's
    // `deserialize_fn` against the resulting `acacia_binary::Value`. Catches
    // regressions where the documented on-disk format and the
    // descriptor's field names drift apart.
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    let toml_text = format!(
        r#"
Tileset = "{tileset_id}"
TileData = "{tile_data_id}"
SortLayer = 1
SortOrder = -2
Projection = "Isometric"
"#
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse canonical TOML");

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    (d.deserialize_fn)(&mut world, entity, &value).expect("deserialize");

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.tileset().id(), tileset_id);
    assert_eq!(m.tile_data().id(), tile_data_id);
    assert!(m.is_empty());
    assert_eq!(m.sort_layer, 1);
    assert_eq!(m.sort_order, -2);
    assert_eq!(m.projection(), Projection::Isometric);
}

#[test]
fn a_node_with_the_old_size_fields_is_refused() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_descriptor(&mut registry);

    let toml_text = format!(
        r#"
Tileset = "{}"
SizeX = 8
SizeY = 4
TileData = "{}"
Projection = "Orthogonal"
"#,
        AssetId::new(),
        AssetId::new()
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse TOML");

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    let err = (d.deserialize_fn)(&mut world, entity, &value).unwrap_err();
    match err {
        NodeError::ComponentDeserialize { message, .. } => {
            assert_eq!(message, "unknown field 'SizeX'");
        }
        other => panic!("expected a deserialize error, got {other:?}"),
    }
    assert!(world.get_component::<Tilemap2D>(entity).is_none());
}
