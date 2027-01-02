use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_node::NodeComponent as _;
use acacia_node::plugin::register_node_runtime_components;
use acacia_node::{NodeComponentRegistry, NodeDimension, create_node, load_node, save_node, to_toml_string};
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_terrain2d::engine::Terrain2DProfileHandle;
use acacia_terrain2d::{ShapePointStyle, Terrain2D, register_terrain_2d_descriptor};
use uuid::Uuid;

fn setup_world() -> World {
    let mut world = World::new();
    register_node_runtime_components(&mut world);
    world.register_component::<Terrain2D>("Terrain2D");
    world
}

fn terrain(open: bool) -> Terrain2D {
    let mut terrain = Terrain2D::default();
    terrain.set_profile_handle(Handle::new(AssetId::new()));
    terrain.set_spline_detail(23).unwrap();
    terrain.set_corner_angle_threshold(47.5).unwrap();
    terrain.set_fill_pixels_per_unit(64.0).unwrap();
    terrain.set_world_space_uv(!open);
    terrain.set_stretch_uv(open);
    terrain
        .set_color(acacia_core::Color::new(0.125, 0.5, 0.75, 0.875))
        .unwrap();
    terrain.set_sort_layer(SortLayer::new(7));
    terrain.set_sort_order(SortOrder::new(-12));
    terrain.set_update_collider(!open);
    terrain.set_collider_detail(11).unwrap();
    terrain.set_collider_offset(-0.25).unwrap();
    let points = vec![
        SplinePoint2D {
            position: Vector2::new(-2.0, -1.0),
            in_tangent: Vector2::new(-0.25, -0.5),
            out_tangent: Vector2::new(0.75, 1.0),
            mode: SplineTangentMode::Broken,
        },
        SplinePoint2D {
            position: Vector2::new(2.0, 0.0),
            in_tangent: Vector2::new(-0.5, 1.0),
            out_tangent: Vector2::new(0.5, -1.0),
            mode: SplineTangentMode::Continuous,
        },
        SplinePoint2D {
            position: Vector2::new(0.0, 3.0),
            ..SplinePoint2D::default()
        },
        SplinePoint2D {
            position: Vector2::new(-1.0, 2.0),
            mode: SplineTangentMode::Auto,
            ..SplinePoint2D::default()
        },
    ];
    let styles = vec![
        ShapePointStyle {
            height: 1.5,
            sprite_variant: -3,
            corner: false,
        },
        ShapePointStyle {
            height: 0.75,
            sprite_variant: 2,
            corner: true,
        },
        ShapePointStyle::default(),
        ShapePointStyle {
            height: 0.0,
            ..ShapePointStyle::default()
        },
    ];
    terrain
        .set_spline(
            Spline2D::default()
                .with_points(points)
                .expect("valid authored points")
                .with_closed(!open),
            SplineData::new(styles),
        )
        .expect("valid authored styles");
    terrain
}

fn assert_terrain(actual: &Terrain2D, expected: &Terrain2D) {
    let encoded = actual.encode_component();
    let fields = encoded.as_table().expect("terrain component table");
    let mut keys: Vec<_> = fields.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "Closed",
            "ColliderDetail",
            "ColliderOffset",
            "ColorA",
            "ColorB",
            "ColorG",
            "ColorR",
            "CornerAngleThreshold",
            "FillPixelsPerUnit",
            "Points",
            "Profile",
            "SortLayer",
            "SortOrder",
            "SplineDetail",
            "StretchUV",
            "UpdateCollider",
            "WorldSpaceUV",
        ]
    );
    assert_eq!(actual.spline(), expected.spline());
    assert_eq!(actual.point_styles(), expected.point_styles());
    assert_eq!(actual.profile().id(), expected.profile().id());
    assert_eq!(actual.spline_detail(), expected.spline_detail());
    assert_eq!(actual.corner_angle_threshold(), expected.corner_angle_threshold());
    assert_eq!(actual.fill_pixels_per_unit(), expected.fill_pixels_per_unit());
    assert_eq!(actual.world_space_uv(), expected.world_space_uv());
    assert_eq!(actual.stretch_uv(), expected.stretch_uv());
    assert_eq!(actual.color(), expected.color());
    assert_eq!(actual.sort_layer(), expected.sort_layer());
    assert_eq!(actual.sort_order(), expected.sort_order());
    assert_eq!(actual.update_collider(), expected.update_collider());
    assert_eq!(actual.collider_detail(), expected.collider_detail());
    assert_eq!(actual.collider_offset(), expected.collider_offset());
    acacia_terrain2d::engine::validate_terrain_2d(actual).expect("loaded terrain remains valid");
}

#[test]
fn node_file_terrain2d_round_trips_its_points() {
    let mut world = setup_world();
    let mut registry = NodeComponentRegistry::new();
    register_terrain_2d_descriptor(&mut registry);

    let closed = create_node(&mut world, NodeDimension::D2);
    world.assign_id(closed);
    world.add_component(closed, terrain(false));
    let open = create_node(&mut world, NodeDimension::D2);
    world.assign_id(open);
    world.add_component(open, terrain(true));
    world.set_parent(open, closed);
    let entities = [closed, open];

    let node_id = Uuid::new_v4();
    let tree = save_node(&world, &registry, node_id, "Terrain shapes", &entities).expect("save terrain node file");
    let text = to_toml_string(&tree).expect("serialize terrain node file");

    let mut loaded_world = setup_world();
    let loaded = load_node(&mut loaded_world, &registry, &text).expect("load terrain node file into a fresh world");
    assert_eq!(loaded.all_entities.len(), entities.len());
    assert_eq!(loaded.node_id, node_id);
    for entity in entities {
        let id = world.get_entity_id(entity).expect("authored node identity");
        let loaded_entity = loaded_world.lookup_by_id(id).expect("loaded node identity");
        assert_eq!(
            *loaded_world
                .get_component::<NodeDimension>(loaded_entity)
                .expect("loaded node dimension"),
            NodeDimension::D2
        );
        let expected = world.get_component::<Terrain2D>(entity).expect("authored terrain");
        let actual = loaded_world
            .get_component::<Terrain2D>(loaded_entity)
            .expect("loaded terrain");
        assert_terrain(&actual, &expected);
    }

    let saved_again = save_node(
        &loaded_world,
        &registry,
        node_id,
        "Terrain shapes",
        &loaded.all_entities,
    )
    .expect("save loaded terrain node file");
    assert_eq!(
        to_toml_string(&saved_again).expect("serialize loaded terrain node file"),
        text
    );
}

#[test]
fn a_saved_terrain_point_carries_the_spline_keys_and_its_style() {
    let encoded = terrain(true).encode_component();
    let fields = encoded.as_table().expect("terrain component table");
    assert_eq!(fields.get("Closed"), Some(&acacia_binary::Value::Boolean(false)));
    let points = fields
        .get("Points")
        .and_then(acacia_binary::Value::as_array)
        .expect("points array");
    let first = points[0].as_table().expect("point table");
    let mut keys: Vec<_> = first.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "Corner",
            "Height",
            "InTangent",
            "Mode",
            "OutTangent",
            "Position",
            "SpriteVariant"
        ]
    );
    let names: Vec<_> = points
        .iter()
        .map(|point| point.as_table().and_then(|table| table.get("Mode")).cloned())
        .collect();
    assert_eq!(
        names,
        ["Broken", "Continuous", "Linear", "Auto"].map(|name| Some(acacia_binary::Value::String(name.into())))
    );

    // A terrain without saved points is a closed shape with none.
    let empty = Terrain2D::decode_component(&acacia_binary::Value::Table(acacia_binary::Table::new()))
        .expect("an empty table decodes");
    assert!(empty.spline().closed());
    assert!(empty.spline().points().is_empty());
    assert!(empty.point_styles().is_empty());
}
