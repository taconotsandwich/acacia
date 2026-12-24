use super::*;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::{ChangeReader, ComponentTypeId};

use crate::camera2d::Camera2D;

fn make_global(pos: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE)
}

#[test]
fn parallax_writes_offset_from_camera_and_scroll_factor() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 20.0)));

    let bg = world.spawn();
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    world.set_component_enabled::<ParallaxLayer>(bg, false);
    parallax_offset_system(&mut world);
    assert!(world.get_component::<ParallaxOffset>(bg).is_none());
    world.set_component_enabled::<ParallaxLayer>(bg, true);

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(5.0, 10.0));
}

/// How many `ParallaxOffset` rows were written since `reader` last looked.
fn offsets_written(world: &World, reader: &mut ChangeReader) -> usize {
    let read = world.change_read(reader);
    let written = world
        .iter_component_changes_by_id(ComponentTypeId::of::<ParallaxOffset>(), read)
        .count();
    reader.advance_to(read.through());
    written
}

#[test]
fn an_offset_is_written_only_when_its_bits_change() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 0.0)));
    let near = world.spawn();
    world.add_component(
        near,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.5),
        },
    );
    let far = world.spawn();
    world.add_component(
        far,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.25),
        },
    );
    let mut reader = ChangeReader::from_start();

    parallax_offset_system(&mut world);
    assert_eq!(
        offsets_written(&world, &mut reader),
        2,
        "both layers get their first offset"
    );

    parallax_offset_system(&mut world);
    assert_eq!(offsets_written(&world, &mut reader), 0, "a still camera writes nothing");
    assert_eq!(
        world.get_component::<ParallaxOffset>(near).unwrap().0,
        Vec2::new(5.0, 0.0)
    );

    *world.get_component_mut::<WorldTransform2D>(camera).unwrap() = make_global(Vec2::new(12.0, 0.0));
    parallax_offset_system(&mut world);
    assert_eq!(
        offsets_written(&world, &mut reader),
        2,
        "a moved camera writes every layer"
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(near).unwrap().0,
        Vec2::new(6.0, 0.0)
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(far).unwrap().0,
        Vec2::new(3.0, 0.0)
    );

    // Minus zero equals zero but is another value: it is still written.
    *world.get_component_mut::<WorldTransform2D>(camera).unwrap() = make_global(Vec2::new(12.0, -0.0));
    parallax_offset_system(&mut world);
    assert_eq!(offsets_written(&world, &mut reader), 2);
    assert!(
        world
            .get_component::<ParallaxOffset>(near)
            .unwrap()
            .0
            .y
            .is_sign_negative()
    );
}

#[test]
fn parallax_no_op_without_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let bg = world.spawn();
    world.add_component(bg, ParallaxLayer::default());
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    assert!(world.get_component::<ParallaxOffset>(bg).is_none());
}

#[test]
fn parallax_picks_highest_priority_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");

    let low = world.spawn();
    world.add_component(
        low,
        Camera2D {
            priority: 0,
            ..Default::default()
        },
    );
    world.add_component(low, make_global(Vec2::new(1.0, 2.0)));

    let high = world.spawn();
    world.add_component(
        high,
        Camera2D {
            priority: 10,
            ..Default::default()
        },
    );
    world.add_component(high, make_global(Vec2::new(100.0, 200.0)));

    let bg = world.spawn();
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(50.0, 100.0));
}

#[test]
fn parallax_reuses_registered_target_scratch() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.insert_resource(ParallaxOffsetScratch {
        targets: Vec::with_capacity(16),
    });
    let original_capacity = world
        .get_resource::<ParallaxOffsetScratch>()
        .unwrap()
        .targets
        .capacity();

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::new(10.0, 20.0)));

    let bg = world.spawn();
    world.add_component(
        bg,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.5),
        },
    );
    world.add_component(bg, make_global(Vec2::ZERO));

    parallax_offset_system(&mut world);

    let scratch = world.get_resource::<ParallaxOffsetScratch>().unwrap();
    assert_eq!(scratch.targets.len(), 0);
    assert_eq!(scratch.targets.capacity(), original_capacity);
    let offset = world.get_component::<ParallaxOffset>(bg).map(|offset| *offset).unwrap();
    assert_eq!(offset.0, Vec2::new(5.0, 10.0));
}

#[test]
fn preparing_a_camera_job_recomputes_offsets_for_that_camera() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    let camera = Camera2D::default();
    let transform = make_global(Vec2::new(-10.0, 20.0));
    let first = world.spawn();
    world.add_component(first, camera);
    world.add_component(first, transform);
    let last = world.spawn();
    world.add_component(
        last,
        Camera2D {
            priority: 1,
            ..Default::default()
        },
    );
    world.add_component(last, make_global(Vec2::new(100.0, 200.0)));
    let sprite = world.spawn();
    world.add_component(
        sprite,
        ParallaxLayer {
            scroll_factor: Vec2::splat(0.5),
        },
    );
    world.add_component(sprite, make_global(Vec2::ZERO));
    parallax_offset_system(&mut world);
    assert_eq!(
        world.get_component::<ParallaxOffset>(sprite).unwrap().0,
        Vec2::new(50.0, 100.0)
    );
    crate::prepare_camera_2d_job(
        &mut world,
        &crate::RenderCamera2D {
            entity: first,
            camera,
            transform,
        },
    );
    assert_eq!(
        world.get_component::<ParallaxOffset>(sprite).unwrap().0,
        Vec2::new(-5.0, 10.0)
    );
    assert_eq!(
        world.get_component::<WorldTransform2D>(sprite).unwrap().position(),
        Vec2::ZERO
    );
}
