use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex};

use acacia_ecs::Transform3D;
use glam::Quat;

use super::*;

fn cloth_world() -> World {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

fn at(position: Vec3) -> WorldTransform3D {
    Transform3D::identity()
        .with_local_position(position.to_script())
        .to_world()
}

fn sphere(radius: f32) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::sphere(radius))
        .unwrap()
}

fn capsule(half_height: f32, radius: f32) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::capsule(half_height, radius))
        .unwrap()
}

/// An entity carrying `collider` with its world placement at `position`.
fn body_at(world: &mut World, collider: Collider3D, position: Vec3) -> Entity {
    let body = world.spawn();
    world.add_component(body, collider);
    world.add_component(body, at(position));
    body
}

fn cloth_listing(world: &mut World, colliders: Vec<Entity>) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        Cloth {
            colliders,
            ..Default::default()
        },
    );
    entity
}

fn resolved_spheres(world: &World, cloth: Entity) -> Vec<SphereColliderDef> {
    world
        .get_component::<Cloth>(cloth)
        .expect("the cloth is still alive")
        .resolved_spheres
        .clone()
}

fn resolved_capsules(world: &World, cloth: Entity) -> Vec<CapsuleColliderDef> {
    world
        .get_component::<Cloth>(cloth)
        .expect("the cloth is still alive")
        .resolved_capsules
        .clone()
}

fn skipped(world: &World, cloth: Entity) -> Vec<Entity> {
    world
        .get_component::<Cloth>(cloth)
        .expect("the cloth is still alive")
        .skipped_colliders
        .clone()
}

#[test]
fn a_listed_sphere_resolves_where_its_entity_stands() {
    let mut world = cloth_world();
    let body = body_at(&mut world, sphere(1.0), Vec3::new(0.0, 2.0, 0.0));
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    assert_eq!(
        resolved_spheres(&world, cloth),
        vec![SphereColliderDef {
            center: Vec3::new(0.0, 2.0, 0.0),
            radius: 1.0,
        }]
    );
    assert!(resolved_capsules(&world, cloth).is_empty());
    assert!(skipped(&world, cloth).is_empty());
}

#[test]
fn a_listed_capsule_lies_along_its_entity_y_axis() {
    let mut world = cloth_world();
    let body = body_at(&mut world, capsule(1.0, 0.5), Vec3::new(1.0, 0.0, 0.0));
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    assert_eq!(
        resolved_capsules(&world, cloth),
        vec![CapsuleColliderDef {
            start: Vec3::new(1.0, -1.0, 0.0),
            end: Vec3::new(1.0, 1.0, 0.0),
            radius: 0.5,
        }]
    );
    assert!(resolved_spheres(&world, cloth).is_empty());
}

/// The defect this whole path exists for: the collider has to be wherever
/// its entity is *now*, not where it was when the reference was made.
#[test]
fn a_collider_follows_the_entity_it_references() {
    let mut world = cloth_world();
    let body = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);
    assert_eq!(resolved_spheres(&world, cloth)[0].center, Vec3::ZERO);

    world.add_component(body, at(Vec3::new(0.0, 3.0, 0.0)));
    cloth_collider_sync_system(&mut world);

    assert_eq!(resolved_spheres(&world, cloth)[0].center, Vec3::new(0.0, 3.0, 0.0));
}

#[test]
fn a_collider_keeps_last_tick_placement_while_its_sources_hold() {
    let mut world = cloth_world();
    let ball = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let limb = body_at(&mut world, capsule(1.0, 0.5), Vec3::ZERO);
    let cloth = cloth_listing(&mut world, vec![ball, limb]);

    cloth_collider_sync_system(&mut world);
    world.add_component(ball, at(Vec3::X));
    world.add_component(limb, at(Vec3::X));
    cloth_collider_sync_system(&mut world);

    let cloth = world.get_component::<Cloth>(cloth).unwrap();
    assert_eq!(cloth.previous_resolved_spheres[0].center, Vec3::ZERO);
    assert_eq!(cloth.previous_resolved_capsules[0].start, Vec3::new(0.0, -1.0, 0.0));
    assert_eq!(cloth.resolved_sphere_sources, vec![ball]);
    assert_eq!(cloth.resolved_capsule_sources, vec![limb]);
}

#[test]
fn replacing_a_collider_resets_its_resolved_history() {
    let mut world = cloth_world();
    let first_ball = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let first_limb = body_at(&mut world, capsule(1.0, 0.5), Vec3::ZERO);
    let replacement_ball = body_at(&mut world, sphere(1.0), Vec3::new(10.0, 0.0, 0.0));
    let replacement_limb = body_at(&mut world, capsule(1.0, 0.5), Vec3::new(10.0, 0.0, 0.0));
    let cloth = cloth_listing(&mut world, vec![first_ball, first_limb]);

    cloth_collider_sync_system(&mut world);
    cloth_collider_sync_system(&mut world);
    world.get_component_mut::<Cloth>(cloth).unwrap().colliders = vec![replacement_ball, replacement_limb];
    cloth_collider_sync_system(&mut world);

    let cloth = world.get_component::<Cloth>(cloth).unwrap();
    assert!(cloth.previous_resolved_spheres.is_empty());
    assert!(cloth.previous_resolved_capsules.is_empty());
    assert_eq!(cloth.resolved_spheres[0].center, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(cloth.resolved_capsules[0].end, Vec3::new(10.0, 1.0, 0.0));
}

/// A quarter turn about Y sends the body's local +Z down its own +X, and
/// the offset rides along with it.
#[test]
fn a_collider_offset_composes_with_the_entity_transform() {
    let mut world = cloth_world();
    let body = world.spawn();
    world.add_component(body, sphere(1.0).with_offset(Vector3::new(0.0, 0.0, 2.0)).unwrap());
    world.add_component(
        body,
        Transform3D::identity()
            .with_local_position(Vector3::new(5.0, 0.0, 0.0))
            .with_local_rotation(Quat::from_rotation_y(FRAC_PI_2).to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    let resolved = resolved_spheres(&world, cloth);
    assert!(
        resolved[0].center.distance(Vec3::new(7.0, 0.0, 0.0)) < 1e-5,
        "the offset must be rotated then translated, got {}",
        resolved[0].center
    );
    assert_eq!(resolved[0].radius, 1.0);
}

#[test]
fn a_uniform_scale_carries_the_radius() {
    let mut world = cloth_world();
    let body = world.spawn();
    world.add_component(body, sphere(0.5).with_offset(Vector3::UNIT_X).unwrap());
    world.add_component(
        body,
        Transform3D::identity().with_local_scale(Vector3::splat(2.0)).to_world(),
    );
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    let resolved = resolved_spheres(&world, cloth);
    assert_eq!(resolved[0].center, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(resolved[0].radius, 1.0);
}

/// A stretched body cannot keep a round cross-section, so the radius follows
/// its widest axis whichever axis that is, while the capsule axis stretches
/// with the body.
#[test]
fn a_non_uniform_scale_grows_the_radius_by_the_largest_axis() {
    let mut world = cloth_world();
    let cloth = world.spawn();
    let scales = [
        Vec3::new(3.0, 1.0, 1.0),
        Vec3::new(1.0, 3.0, 1.0),
        Vec3::new(1.0, 1.0, 3.0),
    ];
    let mut colliders = Vec::new();
    for scale in scales {
        let body = world.spawn();
        world.add_component(body, capsule(1.0, 0.5));
        world.add_component(
            body,
            Transform3D::identity().with_local_scale(scale.to_script()).to_world(),
        );
        colliders.push(body);
    }
    world.add_component(
        cloth,
        Cloth {
            colliders,
            ..Default::default()
        },
    );

    cloth_collider_sync_system(&mut world);

    let resolved = resolved_capsules(&world, cloth);
    assert!(resolved.iter().all(|placed| placed.radius == 1.5), "{resolved:?}");
    assert_eq!(resolved[0].end, Vec3::Y);
    assert_eq!(resolved[1].end, Vec3::new(0.0, 3.0, 0.0));
}

#[test]
fn an_entity_without_a_transform_leaves_the_collider_at_its_offset() {
    let mut world = cloth_world();
    let body = world.spawn();
    world.add_component(body, sphere(1.0).with_offset(Vector3::new(0.0, 4.0, 0.0)).unwrap());
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    assert_eq!(
        resolved_spheres(&world, cloth),
        vec![SphereColliderDef {
            center: Vec3::new(0.0, 4.0, 0.0),
            radius: 1.0,
        }]
    );
}

/// The cloth collides with a trigger as with a solid collider: a trigger only
/// tells the physics engine to report overlaps instead of resolving them.
#[test]
fn a_trigger_collider_counts() {
    let mut world = cloth_world();
    let body = body_at(&mut world, sphere(1.0).with_is_trigger(true), Vec3::ZERO);
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);

    assert_eq!(resolved_spheres(&world, cloth).len(), 1);
    assert!(skipped(&world, cloth).is_empty());
}

#[test]
fn a_shape_other_than_a_sphere_or_capsule_is_skipped() {
    let mut world = cloth_world();
    let crate_body = body_at(&mut world, Collider3D::default(), Vec3::ZERO);
    let ball = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let cloth = cloth_listing(&mut world, vec![crate_body, ball]);

    cloth_collider_sync_system(&mut world);

    assert_eq!(resolved_spheres(&world, cloth).len(), 1);
    assert!(resolved_capsules(&world, cloth).is_empty());
    assert_eq!(skipped(&world, cloth), vec![crate_body]);
}

#[test]
fn an_entity_without_an_enabled_collider_is_skipped_until_it_has_one() {
    let mut world = cloth_world();
    let bare = world.spawn();
    let disabled = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    world.set_component_enabled::<Collider3D>(disabled, false);
    let inactive = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    world.set_active(inactive, false);
    let cloth = cloth_listing(&mut world, vec![bare, disabled, inactive]);

    cloth_collider_sync_system(&mut world);

    assert!(resolved_spheres(&world, cloth).is_empty());
    assert_eq!(skipped(&world, cloth), vec![bare, disabled, inactive]);

    world.add_component(bare, sphere(1.0));
    world.set_component_enabled::<Collider3D>(disabled, true);
    world.set_active(inactive, true);
    cloth_collider_sync_system(&mut world);

    assert_eq!(resolved_spheres(&world, cloth).len(), 3);
    assert!(skipped(&world, cloth).is_empty());
}

#[test]
fn a_despawned_entity_drops_its_collider() {
    let mut world = cloth_world();
    let body = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let cloth = cloth_listing(&mut world, vec![body]);

    cloth_collider_sync_system(&mut world);
    assert_eq!(resolved_spheres(&world, cloth).len(), 1);

    world.despawn(body);
    cloth_collider_sync_system(&mut world);

    assert!(
        resolved_spheres(&world, cloth).is_empty(),
        "a collider whose entity is gone must leave the contact set"
    );
    assert_eq!(skipped(&world, cloth), vec![body]);
}

/// Each cloth lists one kind of entry, so emptying its list is the only thing
/// that can clear what it kept from the tick before.
#[test]
fn a_removed_reference_leaves_nothing_resolved_or_skipped() {
    let mut world = cloth_world();
    let ball = body_at(&mut world, sphere(1.0), Vec3::ZERO);
    let limb = body_at(&mut world, capsule(1.0, 0.5), Vec3::ZERO);
    let bare = world.spawn();
    let cloths = [ball, limb, bare].map(|listed| cloth_listing(&mut world, vec![listed]));

    cloth_collider_sync_system(&mut world);
    assert_eq!(resolved_spheres(&world, cloths[0]).len(), 1);
    assert_eq!(resolved_capsules(&world, cloths[1]).len(), 1);
    assert_eq!(skipped(&world, cloths[2]), vec![bare]);

    for cloth in cloths {
        world.get_component_mut::<Cloth>(cloth).unwrap().colliders.clear();
    }
    cloth_collider_sync_system(&mut world);

    for cloth in cloths {
        assert!(resolved_spheres(&world, cloth).is_empty());
        assert!(resolved_capsules(&world, cloth).is_empty());
        assert!(skipped(&world, cloth).is_empty());
    }
}

#[test]
fn a_cloth_that_references_nothing_resolves_nothing() {
    let mut world = cloth_world();
    let cloth = cloth_listing(&mut world, Vec::new());

    cloth_collider_sync_system(&mut world);

    let cloth = world.get_component::<Cloth>(cloth).unwrap();
    assert!(cloth.resolved_capsules.is_empty());
    assert!(cloth.resolved_spheres.is_empty());
}

#[test]
fn a_disabled_or_inactive_cloth_resolves_nothing() {
    let mut world = cloth_world();
    let body = body_at(&mut world, sphere(1.0), Vec3::new(0.0, 2.0, 0.0));
    let disabled = cloth_listing(&mut world, vec![body]);
    world.set_component_enabled::<Cloth>(disabled, false);
    let inactive = cloth_listing(&mut world, vec![body]);
    world.set_active(inactive, false);

    cloth_collider_sync_system(&mut world);

    assert!(resolved_spheres(&world, disabled).is_empty());
    assert!(resolved_spheres(&world, inactive).is_empty());
}

/// Collects what the fmt subscriber writes, as the 2D physics tests capture a
/// warning.
struct WarningWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for WarningWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Run `ticks` sync passes, returning the warnings each one logged.
fn warnings_per_tick(world: &mut World, ticks: usize, between: impl Fn(&mut World, usize)) -> Vec<Vec<String>> {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let output = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_level(false)
        .with_target(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || WarningWriter(output.clone()))
        .finish();
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        (0..ticks)
            .map(|tick| {
                between(world, tick);
                cloth_collider_sync_system(world);
                let written = String::from_utf8(std::mem::take(&mut *logs.lock().unwrap())).unwrap();
                written.lines().map(|line| line.trim().to_owned()).collect()
            })
            .collect()
    })
}

/// A skip warns on the tick it starts and stays quiet while it lasts, so a
/// cloth listing a box does not log every simulation tick. A collider that
/// recovers and then fails again warns again.
#[test]
fn a_skipped_collider_warns_once_when_it_starts_being_skipped() {
    let mut world = cloth_world();
    let crate_body = body_at(&mut world, Collider3D::default(), Vec3::ZERO);
    let bare = world.spawn();
    let cloth = cloth_listing(&mut world, vec![crate_body, bare]);

    let warnings = warnings_per_tick(&mut world, 4, |world, tick| match tick {
        2 => world.add_component(bare, sphere(1.0)),
        3 => {
            world.remove_component::<Collider3D>(bare);
        }
        _ => {}
    });

    let shape = format!("cloth {cloth:?} skips collider {crate_body:?}: its Collider3D is not a sphere or capsule");
    let missing = format!("cloth {cloth:?} skips collider {bare:?}: it has no enabled Collider3D");
    assert_eq!(warnings[0], vec![shape, missing.clone()]);
    assert!(warnings[1].is_empty(), "{:?}", warnings[1]);
    assert!(warnings[2].is_empty(), "{:?}", warnings[2]);
    assert_eq!(warnings[3], vec![missing]);
}
