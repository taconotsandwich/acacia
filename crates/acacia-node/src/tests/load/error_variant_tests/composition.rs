/// A general root holds 2D and 3D children. Each is a transform root, so its
/// world pose is its own local; a 2D grandchild composes with its 2D parent.
/// The tree saves and loads back with the same hierarchy and poses.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn general_root_holds_2d_and_3d_children_through_load_save_and_propagation() {
    use acacia_ecs::transform2d::WorldTransform2D;
    use glam::{Vec2, Vec3};

    let toml = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-00000000c000"
name = "Composed"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-00000000c001"
name = "Root"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-00000000c002"
name = "Sprite"
parent = "00000000-0000-0000-0000-00000000c001"
dimension = "2d"

[node.transform_2d]
position = [4.0, 5.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-00000000c003"
name = "Badge"
parent = "00000000-0000-0000-0000-00000000c002"
dimension = "2d"

[node.transform_2d]
position = [1.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-00000000c004"
name = "Model"
parent = "00000000-0000-0000-0000-00000000c001"
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );
    let check = |world: &World| {
        let node = |id: u128| world.lookup_by_id(Uuid::from_u128(id)).unwrap();
        let parent = |id: u128| world.get_component::<Parent>(node(id)).map(|p| p.0);
        let position_2d = |id: u128| {
            world
                .get_component::<WorldTransform2D>(node(id))
                .map(|global| global.position())
        };
        let dimension = |id: u128| crate::plugin::node_dimension(world, node(id));

        assert_eq!(dimension(0xc001), Some(NodeDimension::General));
        assert_eq!(dimension(0xc002), Some(NodeDimension::D2));
        assert_eq!(dimension(0xc003), Some(NodeDimension::D2));
        assert_eq!(dimension(0xc004), Some(NodeDimension::D3));
        assert_eq!(parent(0xc002), Some(node(0xc001)));
        assert_eq!(parent(0xc003), Some(node(0xc002)));
        assert_eq!(parent(0xc004), Some(node(0xc001)));
        assert_eq!(position_2d(0xc002), Some(Vec2::new(4.0, 5.0)).to_script());
        assert_eq!(position_2d(0xc003), Some(Vec2::new(5.0, 5.0)).to_script());
        assert_eq!(
            world
                .get_component::<WorldTransform3D>(node(0xc004))
                .map(|global| global.position()),
            Some(Vec3::new(1.0, 2.0, 3.0)).to_script()
        );
    };

    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();
    let loaded = load_node(&mut world, &registry, toml).unwrap();
    check(&world);

    let saved = crate::save::save_node(
        &world,
        &registry,
        loaded.node_id,
        &loaded.node_name,
        &loaded.all_entities,
    )
    .unwrap();
    let saved = crate::save::to_toml_string(&saved).unwrap();
    let mut reloaded = setup_world_2d();
    load_node(&mut reloaded, &registry, &saved).unwrap();
    check(&reloaded);
}
