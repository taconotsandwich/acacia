//! What moves a node through the plugin's transform pass. Every case rests
//! first, so that the pass sees nothing but the one change.

use acacia_benchmark_support::allocations_during;
use acacia_core::{ComponentTypeId, Vector3};
use acacia_ecs::{Children, Entity, Parent, Transform3D};

use super::*;
use crate::systems::root_motion::transform_propagation;

const SETTLING_FRAMES: usize = 4;

fn at(x: f32) -> Transform3D {
    Transform3D::identity().with_local_position(Vector3::new(x, 0.0, 0.0))
}

fn spawn(app: &mut App, local: Transform3D) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, local);
    app.world.insert(entity, WorldTransform3D::identity());
    entity
}

/// A parent at 1 with a child 10 further, both settled.
fn resting_pair() -> (App, Entity, Entity) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);
    app.world.register_component::<Children>("Children");
    let parent = spawn(&mut app, at(1.0));
    let child = spawn(&mut app, at(10.0));
    app.world.set_parent(child, parent);
    rest(&mut app);
    assert_eq!((x(&app, parent), x(&app, child)), (1.0, 11.0));
    (app, parent, child)
}

fn rest(app: &mut App) {
    for _ in 0..SETTLING_FRAMES {
        app.update();
    }
}

fn x(app: &App, entity: Entity) -> f32 {
    app.world.get::<WorldTransform3D>(entity).unwrap().position().x
}

#[test]
fn a_written_local_transform_moves_the_node_and_what_is_below_it() {
    let (mut app, parent, child) = resting_pair();
    *app.world.get_component_mut::<Transform3D>(parent).unwrap() = at(2.0);
    app.update();
    assert_eq!((x(&app, parent), x(&app, child)), (2.0, 12.0));
}

#[test]
fn a_written_world_transform_is_put_back_where_the_local_one_says() {
    let (mut app, parent, child) = resting_pair();
    *app.world.get_component_mut::<WorldTransform3D>(child).unwrap() = WorldTransform3D::identity();
    app.update();
    assert_eq!((x(&app, parent), x(&app, child)), (1.0, 11.0));
}

#[test]
fn a_node_without_a_local_transform_carries_its_children_by_its_world_one() {
    let (mut app, parent, child) = resting_pair();
    app.world.remove_component::<Transform3D>(parent);
    rest(&mut app);
    *app.world.get_component_mut::<WorldTransform3D>(parent).unwrap() = at(3.0).to_world();
    app.update();
    assert_eq!((x(&app, parent), x(&app, child)), (3.0, 13.0));
}

#[test]
fn a_new_node_is_placed() {
    let (mut app, parent, _) = resting_pair();
    let late = spawn(&mut app, at(20.0));
    app.world.set_parent(late, parent);
    app.update();
    assert_eq!(x(&app, late), 21.0);
}

#[test]
fn a_node_moves_with_its_new_parent_and_stays_when_it_loses_it() {
    let (mut app, parent, child) = resting_pair();
    let other = spawn(&mut app, at(5.0));
    rest(&mut app);
    app.world.set_parent(child, other);
    app.update();
    assert_eq!(x(&app, child), 15.0);

    app.world.remove_parent(child);
    app.update();
    assert_eq!(x(&app, child), 10.0);

    app.world.set_parent(child, parent);
    rest(&mut app);
    app.world.despawn(parent);
    app.update();
    assert_eq!(x(&app, child), 10.0);
}

#[test]
fn a_node_whose_parent_component_is_taken_out_goes_back_under_its_local_transform() {
    let (mut app, _, child) = resting_pair();
    let removed = app
        .world
        .remove_component_by_id(child, ComponentTypeId::of::<Parent>())
        .unwrap();
    assert!(removed);
    app.update();
    assert_eq!(x(&app, child), 10.0);
}

#[test]
fn a_node_moved_while_inactive_is_placed_once_it_is_active_again() {
    let (mut app, parent, child) = resting_pair();
    app.world.set_active(parent, false);
    *app.world.get_component_mut::<Transform3D>(parent).unwrap() = at(2.0);
    rest(&mut app);
    assert_eq!((x(&app, parent), x(&app, child)), (1.0, 11.0), "an inactive node stays");

    app.world.set_active(parent, true);
    app.update();
    assert_eq!((x(&app, parent), x(&app, child)), (2.0, 12.0));
}

#[test]
fn a_node_that_leaves_its_socket_goes_back_under_its_local_transform() {
    let (mut app, node, child) = resting_pair();
    let skeleton_entity = app.world.spawn();
    app.world.insert(
        node,
        SocketAttachment3D {
            skeleton_entity,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    *app.world.get_component_mut::<WorldTransform3D>(node).unwrap() = at(7.0).to_world();
    rest(&mut app);
    assert_eq!(
        (x(&app, node), x(&app, child)),
        (7.0, 17.0),
        "a socket's node stays put"
    );

    app.world.remove_component::<SocketAttachment3D>(node);
    app.update();
    assert_eq!((x(&app, node), x(&app, child)), (1.0, 11.0));
}

/// What an input is, and how to give it.
type Input<'a> = (&'a str, &'a dyn Fn(&mut App));

/// A pass that runs gathers the nodes in maps, so one that allocates nothing
/// was skipped. Asking for changes allocates too when there is a new table, so
/// every input is given once before the ones that count.
#[test]
fn the_pass_is_skipped_until_a_node_may_have_moved() {
    let (mut app, parent, child) = resting_pair();
    let skeleton_entity = app.world.spawn();
    let mut pass = transform_propagation();
    pass.initialize(&mut app.world);
    let mut runs = |app: &mut App| allocations_during(|| pass.run(&mut app.world)).1 > 0;

    let inputs: [Input<'_>; 8] = [
        ("a written local transform", &|app| {
            *app.world.get_component_mut::<Transform3D>(parent).unwrap() = at(2.0);
        }),
        ("a written world transform", &|app| {
            *app.world.get_component_mut::<WorldTransform3D>(child).unwrap() = at(4.0).to_world();
        }),
        ("a new node", &|app| {
            spawn(app, at(20.0));
        }),
        ("a node that has a socket", &|app| {
            app.world.insert(
                child,
                SocketAttachment3D {
                    skeleton_entity,
                    bone_index: 0,
                    local_offset: BoneTransform {
                        translation: Vec3::ZERO,
                        rotation: Quat::IDENTITY,
                        scale: Vec3::ONE,
                    },
                },
            );
        }),
        ("a node that lost its socket", &|app| {
            app.world.remove_component::<SocketAttachment3D>(child);
        }),
        ("a node that lost its parent", &|app| app.world.remove_parent(child)),
        ("a node with a parent", &|app| app.world.set_parent(child, parent)),
        ("a node active again", &|app| {
            app.world.set_active(parent, false);
            app.world.set_active(parent, true);
        }),
    ];
    for (_, apply) in inputs {
        apply(&mut app);
        runs(&mut app);
    }
    runs(&mut app);
    assert!(!runs(&mut app), "nothing moved");
    for (input, apply) in inputs {
        apply(&mut app);
        assert!(runs(&mut app), "{input} is an input of the pass");
        assert!(!runs(&mut app), "{input} is answered by one run");
    }
}
