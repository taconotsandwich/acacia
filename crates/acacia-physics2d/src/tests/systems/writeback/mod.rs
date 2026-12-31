use acacia_core::Entity;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::system::function_system::{IntoSystem, System};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use glam::Vec2;

use super::cache_parent_transforms_2d;
use crate::components::Rigidbody2D;
use crate::resources::PhysicsParentTransformCache2D;

fn placed(world: &mut World, x: f32) -> Entity {
    let entity = world.spawn();
    let transform = Transform2D::identity().with_local_position(Vec2::new(x, 0.0));
    world.add_component(entity, transform.to_world());
    entity
}

fn cached(world: &mut World) -> impl Fn(Entity) -> Option<WorldTransform2D> + '_ {
    let mut system = cache_parent_transforms_2d.into_system();
    system.initialize(world);
    system.run(world);
    let cache = world.resource::<PhysicsParentTransformCache2D>();
    move |entity| cache.get(entity).copied()
}

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.insert_resource(PhysicsParentTransformCache2D::default());
    world
}

#[test]
fn the_cache_keeps_the_parent_of_a_body_and_nothing_else() {
    let mut world = world();
    let parent = placed(&mut world, 1.0);
    let body = placed(&mut world, 2.0);
    world.add_component(body, Rigidbody2D::default());
    world.set_parent(body, parent);
    let bystander_parent = placed(&mut world, 3.0);
    let bystander = placed(&mut world, 4.0);
    world.set_parent(bystander, bystander_parent);
    let parent_transform = *world
        .get_component::<WorldTransform2D>(parent)
        .expect("the parent is placed");

    let cached = cached(&mut world);

    assert_eq!(
        cached(parent),
        Some(parent_transform),
        "the writeback asks for a body's parent"
    );
    assert_eq!(cached(body), None, "the body is nobody's parent");
    assert_eq!(cached(bystander_parent), None, "no body hangs under this parent");
    assert_eq!(cached(bystander), None);
}

#[test]
fn the_cache_drops_what_it_kept_once_no_body_has_a_parent() {
    let mut world = world();
    let parent = placed(&mut world, 1.0);
    let body = placed(&mut world, 2.0);
    world.add_component(body, Rigidbody2D::default());
    world.set_parent(body, parent);
    assert!(cached(&mut world)(parent).is_some());

    world.remove_parent(body);

    assert_eq!(cached(&mut world)(parent), None);
}
