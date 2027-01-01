/// A node some system places in the world, as a bone socket is.
#[derive(Clone, Copy)]
struct Mount;

impl acacia_ecs::Component for Mount {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "Mount"
    }
}

fn local_at(x: f32, y: f32, z: f32) -> Transform3D {
    Transform3D::identity().with_local_position(Vector3::new(x, y, z))
}

/// Spawn one node per local transform, each under the one before, and propagate.
fn spawn_chain<const N: usize>(world: &mut World, locals: [Transform3D; N]) -> [acacia_core::Entity; N] {
    let mut parent = None;
    let chain = locals.map(|local| {
        let node = world.spawn();
        world.add_component(node, local);
        world.add_component(node, WorldTransform3D::identity());
        if let Some(parent) = parent.replace(node) {
            world.set_parent(node, parent);
        }
        node
    });
    world.propagate_transforms_3d();
    chain
}

fn move_to(world: &mut World, node: acacia_core::Entity, local: Transform3D) {
    *world.get_component_mut::<Transform3D>(node).unwrap() = local;
}

/// The world positions scripts read, with no callback running.
fn read_positions<const N: usize>(world: &mut World, nodes: [acacia_core::Entity; N]) -> [Vector3; N] {
    enter_world(world, |_| nodes.map(|node| get_global_position(FfiEntity::from(node)))).expect("no world is bound")
}

fn stored_positions<const N: usize>(world: &World, nodes: [acacia_core::Entity; N]) -> [Vector3; N] {
    nodes.map(|node| world.get_component::<WorldTransform3D>(node).unwrap().position())
}

/// Writes and reparents applied since propagation show in the world reads of
/// the node and of everything under it, and propagation then stores the same
/// poses.
#[test]
fn applied_moves_and_reparents_show_before_propagation() {
    let mut world = fresh_world();
    let [top, middle, leaf] = spawn_chain(&mut world, [100.0, 10.0, 1.0].map(|x| local_at(x, 0.0, 0.0)));
    let [other] = spawn_chain(&mut world, [local_at(0.0, 50.0, 0.0)]);

    move_to(&mut world, top, local_at(200.0, 0.0, 0.0));
    let read = read_positions(&mut world, [top, middle, leaf]);
    assert_eq!(read, [Vector3::new(200.0, 0.0, 0.0), Vector3::new(210.0, 0.0, 0.0), Vector3::new(211.0, 0.0, 0.0)]);
    move_to(&mut world, leaf, local_at(2.0, 0.0, 0.0));
    let read = read_positions(&mut world, [top, middle, leaf]);
    assert_eq!(read, [Vector3::new(200.0, 0.0, 0.0), Vector3::new(210.0, 0.0, 0.0), Vector3::new(212.0, 0.0, 0.0)]);
    world.propagate_transforms_3d();
    assert_eq!(stored_positions(&world, [top, middle, leaf]), read);

    world.set_parent(middle, other);
    let read = read_positions(&mut world, [middle, leaf]);
    assert_eq!(read, [Vector3::new(10.0, 50.0, 0.0), Vector3::new(12.0, 50.0, 0.0)]);
    world.propagate_transforms_3d();
    assert_eq!(stored_positions(&world, [middle, leaf]), read);

    world.remove_parent(middle);
    let read = read_positions(&mut world, [middle, leaf]);
    assert_eq!(read, [Vector3::new(10.0, 0.0, 0.0), Vector3::new(12.0, 0.0, 0.0)]);
    world.propagate_transforms_3d();
    assert_eq!(stored_positions(&world, [middle, leaf]), read);
}

/// A callback's pending write composes with what earlier callbacks applied
/// above and below it.
#[test]
fn pending_writes_compose_with_applied_ones() {
    let mut world = fresh_world();
    let [top, middle, leaf] = spawn_chain(&mut world, [100.0, 10.0, 1.0].map(|x| local_at(x, 0.0, 0.0)));
    move_to(&mut world, top, local_at(200.0, 0.0, 0.0));
    move_to(&mut world, leaf, local_at(2.0, 0.0, 0.0));
    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();
        set_position(FfiEntity::from(middle), 20.0, 0.0, 0.0);
        for (node, x) in [(top, 200.0), (middle, 220.0), (leaf, 222.0)] {
            let read = get_global_position(FfiEntity::from(node));
            assert_vec3_eq(read, Vector3::new(x, 0.0, 0.0), "world read mid-callback");
        }
        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// A node its component's system places keeps the pose that system stored,
/// whatever its local transform or its parents do, and its children follow it.
#[test]
fn a_world_placed_node_keeps_its_stored_pose() {
    let mut world = fresh_world();
    world.register_component::<Mount>("Mount");
    acacia_ecs::engine::WorldPlacedComponents::register::<Mount>(&mut world);
    let [top, mount, leaf] = spawn_chain(&mut world, [100.0, 10.0, 1.0].map(|x| local_at(x, 0.0, 0.0)));
    world.add_component(mount, Mount);
    world.add_component(mount, local_at(0.0, 70.0, 0.0).to_world());
    world.add_component(leaf, local_at(1.0, 70.0, 0.0).to_world());

    move_to(&mut world, top, local_at(200.0, 0.0, 0.0));
    move_to(&mut world, mount, local_at(30.0, 0.0, 0.0));
    assert_eq!(read_positions(&mut world, [mount, leaf]), [Vector3::new(0.0, 70.0, 0.0), Vector3::new(1.0, 70.0, 0.0)]);
    move_to(&mut world, leaf, local_at(2.0, 0.0, 0.0));
    assert_eq!(read_positions(&mut world, [mount, leaf]), [Vector3::new(0.0, 70.0, 0.0), Vector3::new(2.0, 70.0, 0.0)]);

    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();
        set_position(FfiEntity::from(mount), 40.0, 0.0, 0.0);
        for (node, expected) in [(mount, Vector3::new(0.0, 70.0, 0.0)), (leaf, Vector3::new(2.0, 70.0, 0.0))] {
            assert_vec3_eq(get_global_position(FfiEntity::from(node)), expected, "placed node mid-callback");
        }
        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// A node with a world transform and no local one is where its world transform
/// says, and a child moved since propagation follows it.
#[test]
fn a_node_with_no_local_transform_is_where_its_world_transform_says() {
    let mut world = fresh_world();
    let base = world.spawn();
    world.add_component(base, local_at(0.0, 70.0, 0.0).to_world());
    let [leaf] = spawn_chain(&mut world, [local_at(1.0, 0.0, 0.0)]);
    world.set_parent(leaf, base);
    assert_eq!(read_positions(&mut world, [base, leaf]), [Vector3::new(0.0, 70.0, 0.0), Vector3::new(1.0, 70.0, 0.0)]);
}
