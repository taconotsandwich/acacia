use super::*;
use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{RectInt, Vector2Int};
use acacia_ecs::World;

#[test]
fn descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    let e = world.spawn();
    let m = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(tileset_id))
        .with_tile_data_handle(Handle::<TileData2D>::new(tile_data_id))
        .with_cell_bounds(RectInt::new(Vector2Int::new(-4, 2), Vector2Int::new(64, 32)))
        .unwrap()
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(-3));
    world.add_component(e, m);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();

    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
    assert_eq!(m2.tileset().id(), tileset_id);
    assert_eq!(m2.tile_data().id(), tile_data_id);
    // The bounds come from the tile data at hydration, not the node.
    assert_eq!(m2.cell_bounds(), RectInt::default());
    assert_eq!(m2.sort_layer(), SortLayer::new(2));
    assert_eq!(m2.sort_order(), SortOrder::new(-3));
    assert!(m2.tiles().is_empty());
    // Default projection survives a round-trip.
    assert_eq!(m2.projection(), TilemapProjection::Orthogonal);
}

#[test]
fn projection_and_stagger_round_trip_under_their_canonical_names() {
    // Every projection and stagger through serialize -> deserialize, so a
    // converter writing `Projection = "Hexagonal"` lands a working tilemap.
    let cases = [
        (TilemapProjection::Orthogonal, "Orthogonal", TilemapStaggerAxis::X, "X"),
        (TilemapProjection::Isometric, "Isometric", TilemapStaggerAxis::Y, "Y"),
        (TilemapProjection::Staggered, "Staggered", TilemapStaggerAxis::X, "X"),
        (TilemapProjection::Hexagonal, "Hexagonal", TilemapStaggerAxis::Y, "Y"),
    ];
    for (index, (projection, projection_name, axis, axis_name)) in cases.into_iter().enumerate() {
        let (stagger_index, index_name) = if index % 2 == 0 {
            (TilemapStaggerIndex::Even, "Even")
        } else {
            (TilemapStaggerIndex::Odd, "Odd")
        };
        let hex_side_length = 7 * index as u32;
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_2d_descriptor(&mut registry);

        let e = world.spawn();
        let m = Tilemap2D::default()
            .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
            .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
            .with_cell_bounds(RectInt::new(Vector2Int::ZERO, Vector2Int::new(8, 8)))
            .unwrap()
            .with_projection(projection)
            .with_stagger_axis(axis)
            .with_stagger_index(stagger_index)
            .with_hex_side_length(hex_side_length);
        world.add_component(e, m);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();

        let table = v.as_table().expect("serialized table");
        let text = |field: &str| table.get(field).and_then(|v| v.as_str()).map(str::to_string);
        assert_eq!(text("Projection").as_deref(), Some(projection_name));
        assert_eq!(text("StaggerAxis").as_deref(), Some(axis_name));
        assert_eq!(text("StaggerIndex").as_deref(), Some(index_name));
        assert_eq!(
            table.get("HexSideLength").and_then(|v| v.as_integer()),
            Some(i64::from(hex_side_length))
        );

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();
        let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
        assert_eq!(m2.projection(), projection);
        assert_eq!(m2.stagger_axis(), axis);
        assert_eq!(m2.stagger_index(), stagger_index);
        assert_eq!(m2.hex_side_length(), hex_side_length);
    }
}

#[test]
fn absent_stagger_fields_take_the_tiled_defaults() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let mut t = acacia_binary::Table::new();
    t.insert("Projection".into(), acacia_binary::Value::String("Hexagonal".into()));
    let v = acacia_binary::Value::Table(t);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    (d.deserialize_fn)(&mut world, e, &v).unwrap();
    let m = world.get_component::<Tilemap2D>(e).unwrap();
    assert_eq!(m.projection(), TilemapProjection::Hexagonal);
    assert_eq!(m.stagger_axis(), TilemapStaggerAxis::Y);
    assert_eq!(m.stagger_index(), TilemapStaggerIndex::Odd);
    assert_eq!(m.hex_side_length(), 0);
}

#[test]
fn stagger_fields_reject_unknown_values() {
    for (field, value) in [
        ("StaggerAxis", acacia_binary::Value::String("Z".into())),
        ("StaggerIndex", acacia_binary::Value::String("Third".into())),
        ("StaggerAxis", acacia_binary::Value::Integer(1)),
        ("HexSideLength", acacia_binary::Value::Integer(-1)),
    ] {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_2d_descriptor(&mut registry);

        let mut t = acacia_binary::Table::new();
        t.insert("Projection".into(), acacia_binary::Value::String("Staggered".into()));
        t.insert(field.into(), value);
        let v = acacia_binary::Value::Table(t);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        let err = (d.deserialize_fn)(&mut world, e, &v).unwrap_err();
        assert!(matches!(err, NodeError::ComponentDeserialize { .. }), "{field}");
        assert!(world.get_component::<Tilemap2D>(e).is_none(), "{field}");
    }
}

#[test]
fn an_absent_projection_is_orthogonal() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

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
    (d.deserialize_fn)(&mut world, e, &v).unwrap();
    assert_eq!(
        world.get_component::<Tilemap2D>(e).unwrap().projection(),
        TilemapProjection::Orthogonal
    );
}

#[test]
fn projection_rejects_unknown_variant() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let mut t = acacia_binary::Table::new();
    t.insert(
        "Tileset".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "TileData".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert("Projection".into(), acacia_binary::Value::String("Triangular".into()));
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
    register_tilemap_2d_descriptor(&mut registry);

    let mut t = acacia_binary::Table::new();
    t.insert(
        "Tileset".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert(
        "TileData".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    t.insert("Projection".into(), acacia_binary::Value::String("Orthogonal".into()));
    // SortLayer/SortOrder omitted — should default to 0.
    let v = acacia_binary::Value::Table(t);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    (d.deserialize_fn)(&mut world, e, &v).unwrap();

    let m = world.get_component::<Tilemap2D>(e).unwrap();
    assert_eq!(m.cell_bounds(), RectInt::default());
    assert_eq!(m.sort_layer(), SortLayer::new(0));
    assert_eq!(m.sort_order(), SortOrder::new(0));
    assert!(m.tiles().is_empty());
    assert_eq!(m.color(), Color::WHITE);
    assert!(m.tint_palette().is_empty());
}

#[test]
fn deserialize_rejects_non_table_value() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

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
    register_tilemap_2d_descriptor(&mut registry);

    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    let toml_text = format!(
        r#"
Tileset = "{tileset_id}"
TileData = "{tile_data_id}"
SortLayer = 1
SortOrder = -2
Projection = "Isometric"
StaggerAxis = "X"
StaggerIndex = "Even"
HexSideLength = 6
Color = [1.0, 1.0, 1.0, 1.0]
TintPalette = [[1.0, 1.0, 1.0, 1.0], [1.0, 0.5, 0.5, 1.0]]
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
    assert_eq!(m.sort_layer(), SortLayer::new(1));
    assert_eq!(m.sort_order(), SortOrder::new(-2));
    assert_eq!(m.projection(), TilemapProjection::Isometric);
    assert_eq!(m.stagger_axis(), TilemapStaggerAxis::X);
    assert_eq!(m.stagger_index(), TilemapStaggerIndex::Even);
    assert_eq!(m.hex_side_length(), 6);
    assert_eq!(m.color(), Color::WHITE);
    assert_eq!(m.tint_palette(), [Color::WHITE, Color::new(1.0, 0.5, 0.5, 1.0)]);
}

#[test]
fn a_tilemap_saved_without_the_stagger_fields_loads_unchanged() {
    // The node fields a tilemap held before staggered and hexagonal layouts:
    // it loads with the same values and the default stagger, and saves back
    // the same fields plus the stagger defaults.
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    let toml_text = format!(
        r#"
Tileset = "{tileset_id}"
TileData = "{tile_data_id}"
SortLayer = 3
SortOrder = 5
Projection = "Isometric"
Color = [1.0, 0.5, 0.25, 1.0]
TintPalette = [[1.0, 1.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0]]
"#
    );
    let saved: acacia_binary::Value = toml::from_str(&toml_text).expect("parse saved TOML");

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    (d.deserialize_fn)(&mut world, entity, &saved).expect("deserialize");
    {
        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.projection(), TilemapProjection::Isometric);
        assert_eq!(m.stagger_axis(), TilemapStaggerAxis::Y);
        assert_eq!(m.stagger_index(), TilemapStaggerIndex::Odd);
        assert_eq!(m.hex_side_length(), 0);
        assert_eq!(m.color(), Color::new(1.0, 0.5, 0.25, 1.0));
        assert_eq!(m.tint_palette(), [Color::WHITE, Color::new(0.0, 1.0, 0.0, 1.0)]);
    }

    let resaved = (d.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();
    let resaved = resaved.as_table().expect("serialized table");
    for (key, value) in saved.as_table().expect("saved table") {
        assert_eq!(resaved.get(key), Some(value), "{key}");
    }
    assert_eq!(
        resaved.get("StaggerAxis"),
        Some(&acacia_binary::Value::String("Y".into()))
    );
    assert_eq!(
        resaved.get("StaggerIndex"),
        Some(&acacia_binary::Value::String("Odd".into()))
    );
    assert_eq!(resaved.get("HexSideLength"), Some(&acacia_binary::Value::Integer(0)));
    assert_eq!(resaved.len(), FIELDS.len());
}

#[test]
fn a_hexagonal_tilemap_keeps_its_tint_through_a_round_trip() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let color = Color::new(0.5, 0.25, 1.0, 0.75);
    let palette = [Color::WHITE, Color::new(1.0, 0.0, 0.0, 1.0)];
    let mut m = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_projection(TilemapProjection::Hexagonal)
        .with_stagger_axis(TilemapStaggerAxis::X)
        .with_stagger_index(TilemapStaggerIndex::Even)
        .with_hex_side_length(12);
    m.set_color(color);
    m.set_tint_palette(&palette).unwrap();
    let e = world.spawn();
    world.add_component(e, m);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();
    let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
    assert_eq!(m2.projection(), TilemapProjection::Hexagonal);
    assert_eq!(m2.stagger_axis(), TilemapStaggerAxis::X);
    assert_eq!(m2.stagger_index(), TilemapStaggerIndex::Even);
    assert_eq!(m2.hex_side_length(), 12);
    assert_eq!(m2.color(), color);
    assert_eq!(m2.tint_palette(), palette);
}

fn tinted_table(color: acacia_binary::Value, palette: acacia_binary::Value) -> acacia_binary::Value {
    let mut t = acacia_binary::Table::new();
    t.insert("Projection".into(), acacia_binary::Value::String("Orthogonal".into()));
    t.insert("Color".into(), color);
    t.insert("TintPalette".into(), palette);
    acacia_binary::Value::Table(t)
}

fn deserialize_message(value: &acacia_binary::Value) -> String {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let e = world.spawn();
    match (d.deserialize_fn)(&mut world, e, value) {
        Err(NodeError::ComponentDeserialize { message, .. }) => {
            assert!(world.get_component::<Tilemap2D>(e).is_none());
            message
        }
        other => panic!("{value:?} deserialized to {other:?}"),
    }
}

#[test]
fn color_and_tint_palette_round_trip() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);

    let color = Color::new(0.5, 0.25, 1.0, 0.75);
    let palette = [
        Color::WHITE,
        Color::new(1.0, 0.0, 0.0, 1.0),
        Color::new(0.0, 0.5, 0.0, 0.5),
    ];
    let mut m = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()));
    m.set_color(color);
    m.set_tint_palette(&palette).unwrap();
    let e = world.spawn();
    world.add_component(e, m);

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();
    let palette_value = v
        .as_table()
        .and_then(|t| t.get("TintPalette"))
        .and_then(|p| p.as_array());
    assert_eq!(palette_value.map(Vec::len), Some(3));

    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();
    let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
    assert_eq!(m2.color(), color);
    assert_eq!(m2.tint_palette(), palette);
}

#[test]
fn the_default_value_is_an_untinted_tilemap() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();

    let v = (d.default_fn.as_ref().unwrap())().unwrap();
    let t = v.as_table().unwrap();
    assert_eq!(t.get("Color"), Some(&Color::WHITE.encode_field()));
    assert_eq!(t.get("TintPalette"), Some(&acacia_binary::Value::Array(Vec::new())));
    let fields = &d.component_descriptor.fields;
    assert_eq!(fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), FIELDS);
    let field_type = |name: &str| fields.iter().find(|f| f.name == name).map(|f| f.ty.clone());
    assert_eq!(field_type("Color"), Some(acacia_api_desc::FieldType::Color));
    assert_eq!(
        field_type("TintPalette"),
        Some(acacia_api_desc::FieldType::Array {
            element: Box::new(acacia_api_desc::FieldType::Color)
        })
    );

    let e = world.spawn();
    (d.deserialize_fn)(&mut world, e, &v).unwrap();
    let m = world.get_component::<Tilemap2D>(e).unwrap();
    assert_eq!(m.color(), Color::WHITE);
    assert!(m.tint_palette().is_empty());
}

#[test]
fn tint_fields_the_tilemap_refuses_fail_the_component() {
    use acacia_binary::Value;

    let white = || Color::WHITE.encode_field();
    let colors = |colors: &[Color]| Value::Array(colors.iter().map(|c| c.encode_field()).collect());

    assert_eq!(
        deserialize_message(&tinted_table(
            Value::Array([1.5, 0.0, 0.0, 1.0].map(Value::Float).to_vec()),
            colors(&[])
        )),
        "field 'Color' must have channels in 0..=1"
    );
    assert_eq!(
        deserialize_message(&tinted_table(Value::Float(1.0), colors(&[]))),
        "field 'Color' must be a 4-element color array"
    );
    assert_eq!(
        deserialize_message(&tinted_table(white(), Value::Float(1.0))),
        "field 'TintPalette' must be an array of colors"
    );
    assert_eq!(
        deserialize_message(&tinted_table(white(), Value::Array(vec![Value::Float(1.0)]))),
        "field 'TintPalette' must be a 4-element color array"
    );
    assert_eq!(
        deserialize_message(&tinted_table(white(), colors(&[Color::BLACK]))),
        format!(
            "field 'TintPalette' is refused: {}",
            crate::TilemapTintError::FirstColorNotWhite(Color::BLACK)
        )
    );
    assert_eq!(
        deserialize_message(&tinted_table(white(), colors(&[Color::WHITE; 257]))),
        format!(
            "field 'TintPalette' is refused: {}",
            crate::TilemapTintError::TooManyColors(257)
        )
    );
}

#[test]
fn auto_tile_seed_defaults_to_zero_when_absent_and_round_trips() {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_2d_descriptor(&mut registry);
    let d = registry.get_by_name(SCHEMA_NAME).unwrap();

    let empty = acacia_binary::Value::Table(acacia_binary::Table::new());
    let e0 = world.spawn();
    (d.deserialize_fn)(&mut world, e0, &empty).unwrap();
    assert_eq!(world.get_component::<Tilemap2D>(e0).unwrap().auto_tile_seed(), 0);

    let e1 = world.spawn();
    let seeded = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::NIL))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::NIL))
        .with_auto_tile_seed(0xDEAD_BEEF_CAFE_BABE);
    world.add_component(e1, seeded);
    let encoded = (d.serialize_fn.as_ref().unwrap())(&world, e1).unwrap().unwrap();
    let e2 = world.spawn();
    (d.deserialize_fn)(&mut world, e2, &encoded).unwrap();
    assert_eq!(
        world.get_component::<Tilemap2D>(e2).unwrap().auto_tile_seed(),
        0xDEAD_BEEF_CAFE_BABE
    );
}
