use acacia_core::Vector3;
use acacia_physics3d::{Collider3D, ColliderShape3D};
use glam::Vec3;

use super::*;
use crate::cloth_data::ClothParticle;

fn ticking_app() -> App {
    let mut app = App::new();
    app.add_plugin(ClothSimulationPlugin);
    app.world.register_component::<Collider3D>("Collider3D");
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 1.0 / 60.0,
        delta_secs: 1.0 / 60.0,
        ..FixedTimestep::new()
    });
    app
}

fn at(app: &mut App, entity: acacia_core::Entity, height: f32) {
    app.world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, height, 0.0))
            .to_world(),
    );
}

/// One particle dropped down a referenced sphere's axis: it comes to rest
/// exactly the radius above the sphere's center, so the height reads the
/// collider's world placement directly.
fn dropped_onto(app: &mut App, cloth: acacia_core::Entity, ticks: usize) -> f32 {
    for _ in 0..ticks {
        app.update();
    }
    app.world.get::<Cloth>(cloth).unwrap().particles[0].position.y
}

/// A cloth one particle above `body`, which carries a unit sphere collider
/// the cloth lists.
fn cloth_over(app: &mut App, body: acacia_core::Entity) -> Cloth {
    let sphere = Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 1.0 });
    app.world.insert(body, sphere);
    Cloth {
        solver_frequency: 10,
        use_gravity: true,
        gravity: Vector3::new(0.0, -9.81, 0.0),
        particles: vec![ClothParticle::new(Vec3::new(0.0, 3.0, 0.0), 1.0)],
        colliders: vec![body],
        ..Default::default()
    }
}

/// The defect: a collider used to keep whatever world position it was
/// pushed at, so a body that walked away left its collider behind. The
/// cloth now rides the body it is skinned against, and comes to rest on
/// the surface where that body currently stands.
#[test]
fn a_resting_cloth_follows_the_collider_entity_that_carries_it() {
    let mut app = ticking_app();
    let body = app.world.spawn();
    at(&mut app, body, 0.0);
    let cloth = app.world.spawn();
    let over = cloth_over(&mut app, body);
    app.world.insert(cloth, over);

    assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

    at(&mut app, body, -1.0);

    assert_eq!(dropped_onto(&mut app, cloth, 180), 0.0);
}

/// The same tracking read from the other side: a body that rises into a
/// resting cloth pushes it out of the shape on the very next tick instead
/// of leaving it buried inside the collider's new position.
#[test]
fn a_rising_collider_entity_pushes_the_cloth_it_carries() {
    let mut app = ticking_app();
    let body = app.world.spawn();
    at(&mut app, body, 0.0);
    let cloth = app.world.spawn();
    let over = cloth_over(&mut app, body);
    app.world.insert(cloth, over);

    assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

    at(&mut app, body, 0.5);

    let height = dropped_onto(&mut app, cloth, 1);
    assert!(
        height >= 1.5,
        "a cloth the collider rose into must end up outside it, y = {height}"
    );
}

#[test]
fn a_despawned_collider_entity_stops_holding_the_cloth_up() {
    let mut app = ticking_app();
    let body = app.world.spawn();
    at(&mut app, body, 0.0);
    let cloth = app.world.spawn();
    let over = cloth_over(&mut app, body);
    app.world.insert(cloth, over);

    assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

    app.world.despawn(body);

    assert!(
        dropped_onto(&mut app, cloth, 120) < -1.0,
        "a cloth held up by a collider whose entity is gone must fall"
    );
}

#[test]
fn a_removed_reference_stops_holding_the_cloth_up() {
    let mut app = ticking_app();
    let body = app.world.spawn();
    at(&mut app, body, 0.0);
    let cloth = app.world.spawn();
    let over = cloth_over(&mut app, body);
    app.world.insert(cloth, over);

    assert_eq!(dropped_onto(&mut app, cloth, 120), 1.0);

    app.world.get_mut::<Cloth>(cloth).unwrap().colliders.clear();

    assert!(
        dropped_onto(&mut app, cloth, 120) < -1.0,
        "a cloth whose collider reference was removed must fall"
    );
}

#[test]
fn simulation_plugin_runs_without_render_resources() {
    let mut app = App::new();
    app.add_plugin(ClothSimulationPlugin);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 1.0 / 60.0,
        delta_secs: 1.0 / 60.0,
        ..FixedTimestep::new()
    });

    let entity = app.world.spawn();
    let mut cloth = Cloth::default();
    cloth.particles.push(ClothParticle::new(Vec3::ZERO, 1.0));
    app.world.insert(entity, cloth);

    app.update();

    let cloth = app.world.get::<Cloth>(entity).unwrap();
    assert!(cloth.particles[0].position.y < 0.0);
}

#[test]
fn an_inactive_cloth_holds_still_until_it_is_enabled() {
    let mut app = ticking_app();
    let entity = app.world.spawn();
    let mut cloth = Cloth::default();
    cloth.particles.push(ClothParticle::new(Vec3::ZERO, 1.0));
    app.world.insert(entity, cloth);
    app.world.set_active(entity, false);

    app.update();
    let height = |app: &App| app.world.get::<Cloth>(entity).unwrap().particles[0].position.y;
    assert_eq!(height(&app), 0.0);

    app.world.set_active(entity, true);
    app.update();
    assert!(height(&app) < 0.0);
}
