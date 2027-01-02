use crate::World;
use crate::engine::WorldPlacedComponents;
#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-2d")]
use acacia_core::engine::ToGlam;

#[derive(Clone, Copy)]
struct Socket;
crate::impl_component!(Socket);

#[derive(Clone, Copy)]
struct Rider;
crate::impl_component!(Rider);

#[derive(Clone, Copy)]
struct Prop;
crate::impl_component!(Prop);

/// Only a node with a registered component is placed by that component's
/// system, however often and in whatever order the types are registered.
#[test]
fn registered_components_place_the_nodes_that_have_them() {
    let mut world = World::new();
    world.register_component::<Socket>("Socket");
    world.register_component::<Rider>("Rider");
    world.register_component::<Prop>("Prop");
    let [socket, rider, prop, bare] = core::array::from_fn(|_| world.spawn());
    world.add_component(socket, Socket);
    world.add_component(rider, Rider);
    world.add_component(prop, Prop);

    WorldPlacedComponents::register::<Socket>(&mut world);
    WorldPlacedComponents::register::<Rider>(&mut world);
    WorldPlacedComponents::register::<Socket>(&mut world);

    let placed = world.resource::<WorldPlacedComponents>();
    assert_eq!(
        [socket, rider, prop, bare].map(|node| placed.place(&world, node)),
        [true, true, false, false]
    );
}

#[cfg(feature = "dimension-2d")]
#[test]
fn visual_pose_2d_interpolates_shortest_arc_and_composes_hierarchy_children() {
    use core::f32::consts::PI;
    use glam::Vec2;

    use crate::engine::{
        PreviousPoseReader2D, PreviousPoseWatch2D, blend_world_transform_2d, has_any_previous_pose_2d,
        has_interpolated_pose_2d_in_ancestry, interpolation_alpha, visual_world_transform_2d,
        world_interpolation_alpha, world_transform_2d,
    };
    use crate::{Active, Added, Changed, Children, Entity, FixedTimestep, Parent, Transform2D, WorldTransform2D};

    #[derive(Clone, Copy)]
    struct Driver(bool);
    crate::impl_component!(Driver);

    #[derive(Clone, Copy)]
    struct PrevPose(WorldTransform2D);
    crate::impl_component!(PrevPose);

    fn read_prev(world: &World, entity: Entity) -> Option<WorldTransform2D> {
        let row = world.query_one::<(&Driver, &PrevPose), Active, ()>(entity)?;
        let (driver, prev) = row.get();
        driver.0.then_some(prev.0)
    }

    fn poll_prev(world: &World, watch: &mut PreviousPoseWatch2D) -> bool {
        let mut any = false;
        world.query_each_tracked::<Entity, Active, Added<Driver>>(&mut watch.driver_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<Driver>>(&mut watch.driver_changed, |_| any = true);
        world.query_each_tracked::<Entity, Active, Added<PrevPose>>(&mut watch.previous_added, |_| any = true);
        world.query_each_tracked::<Entity, Active, Changed<PrevPose>>(&mut watch.previous_changed, |_| any = true);
        any
    }

    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Driver>("Driver");
    world.register_component::<PrevPose>("PrevPose");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    assert_eq!(interpolation_alpha(None), 1.0);
    assert_eq!(world_interpolation_alpha(&world), 1.0);
    assert!(!has_any_previous_pose_2d(&world));

    PreviousPoseReader2D::register::<Driver, PrevPose>(&mut world, read_prev, poll_prev);
    let reader = *world.resource::<PreviousPoseReader2D>();
    assert_eq!(reader.driver_component(), crate::ComponentTypeId::of::<Driver>());
    assert_eq!(reader.previous_component(), crate::ComponentTypeId::of::<PrevPose>());

    let mut fixed = FixedTimestep::with_fixed_delta(0.1);
    fixed.accumulator = f32::NAN;
    assert_eq!(interpolation_alpha(Some(&fixed)), 1.0);
    fixed.accumulator = f32::INFINITY;
    assert_eq!(interpolation_alpha(Some(&fixed)), 1.0);
    fixed.accumulator = f32::NEG_INFINITY;
    assert_eq!(interpolation_alpha(Some(&fixed)), 1.0);
    fixed.accumulator = 0.025;
    world.insert_resource(fixed);
    let alpha = world_interpolation_alpha(&world);
    assert!((alpha - 0.25).abs() < 1e-6);

    let root = world.spawn();
    let prev = world_transform_2d(Vec2::new(0.0, 4.0), 3.10, Vec2::ONE);
    let curr = world_transform_2d(Vec2::new(8.0, 0.0), -3.10, Vec2::splat(3.0));
    world.add_component(root, Transform2D::identity());
    world.add_component(root, curr);
    world.add_component(root, Driver(true));
    world.add_component(root, PrevPose(prev));

    let child = world.spawn();
    let child_local = Transform2D::identity().with_local_position(Vector2::new(1.0, 0.0));
    world.add_component(child, child_local);
    world.add_component(child, curr.combined_with_local(&child_local));
    world.set_parent(child, root);

    let uninterpolated = world.spawn();
    world.add_component(uninterpolated, Transform2D::identity());
    world.add_component(uninterpolated, world_transform_2d(Vec2::new(5.0, 5.0), 0.0, Vec2::ONE));
    world.add_component(uninterpolated, Driver(false));
    world.add_component(uninterpolated, PrevPose(prev));

    let mut watch = PreviousPoseWatch2D::default();
    assert!(reader.poll_changes(&world, &mut watch));
    assert!(!reader.poll_changes(&world, &mut watch));

    assert!(has_any_previous_pose_2d(&world));
    assert!(has_interpolated_pose_2d_in_ancestry(&world, root));
    assert!(has_interpolated_pose_2d_in_ancestry(&world, child));
    assert!(!has_interpolated_pose_2d_in_ancestry(&world, uninterpolated));

    let root_vis = visual_world_transform_2d(&world, root, &curr, 0.5);
    assert_eq!(root_vis, blend_world_transform_2d(&prev, &curr, 0.5));
    assert!((root_vis.position().to_glam() - Vec2::new(4.0, 2.0)).length() < 1e-5);
    assert!((root_vis.scale().to_glam() - Vec2::splat(2.0)).length() < 1e-5);
    assert!(
        (root_vis.rotation().abs() - PI).abs() < 1e-4,
        "expected shortest-arc midpoint near +/- PI, got {}",
        root_vis.rotation()
    );

    let child_curr = *world.get_component::<WorldTransform2D>(child).unwrap();
    let child_vis = visual_world_transform_2d(&world, child, &child_curr, 0.5);
    let expected_child = root_vis.combined_with_local(&child_local);
    assert!((child_vis.position() - expected_child.position()).length() < 1e-5);
    assert!((child_vis.rotation() - expected_child.rotation()).abs() < 1e-5);

    let grandchild = world.spawn();
    world.add_component(grandchild, Transform2D::identity());
    world.add_component(grandchild, child_curr);
    world.set_parent(grandchild, child);

    let nested_root = world.spawn();
    world.add_component(nested_root, Transform2D::identity());
    world.add_component(nested_root, curr);
    world.add_component(nested_root, Driver(true));
    world.add_component(nested_root, PrevPose(prev));
    world.set_parent(nested_root, root);

    let nested_child = world.spawn();
    world.add_component(nested_child, Transform2D::identity());
    world.add_component(nested_child, curr);
    world.set_parent(nested_child, nested_root);

    let inactive_child = world.spawn();
    world.add_component(inactive_child, Transform2D::identity());
    world.add_component(inactive_child, curr);
    world.set_parent(inactive_child, root);
    world.set_active(inactive_child, false);

    let bare_child = world.spawn();
    world.set_parent(bare_child, root);

    let mut visited = alloc::vec::Vec::new();
    reader.for_each_interpolated_entity(&world, |entity| visited.push(entity));
    assert_eq!(visited.len(), 5);
    for expected in [root, child, grandchild, nested_root, nested_child] {
        assert_eq!(visited.iter().filter(|&&e| e == expected).count(), 1);
    }
    assert!(!visited.contains(&uninterpolated));
    assert!(!visited.contains(&inactive_child));
    assert!(!visited.contains(&bare_child));
}
