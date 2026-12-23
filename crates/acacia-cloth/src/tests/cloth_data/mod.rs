use super::*;

#[test]
fn component_name_matches_3d_public_api() {
    assert_eq!(Cloth::name(), "Cloth");
}

#[test]
fn a_cloned_cloth_follows_the_copies_of_the_colliders_the_clone_copied() {
    use acacia_ecs::{Children, Parent, World};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let outside = world.spawn();
    let character = world.spawn();
    let body = world.spawn();
    world.set_parent(body, character);
    let capsule = |entity| ClothCapsuleCollider {
        entity,
        start: Vec3::ZERO,
        end: Vec3::Y,
        radius: 0.25,
    };
    let sphere = |entity| ClothSphereCollider {
        entity,
        center: Vec3::X,
        radius: 0.5,
    };
    world.insert(
        character,
        Cloth {
            capsule_colliders: vec![capsule(body), capsule(outside)],
            sphere_colliders: vec![sphere(body)],
            resolved_capsule_sources: vec![capsule(body)],
            resolved_sphere_sources: vec![sphere(outside)],
            ..Cloth::default()
        },
    );

    let copy = world
        .clone_entity_recursive(character, None)
        .expect("live character clones");

    let body_copy = world.get::<Children>(copy).expect("the copy has the body").0[0];
    let cloth = world.get::<Cloth>(copy).expect("the copy keeps its cloth");
    assert_eq!(cloth.capsule_colliders, vec![capsule(body_copy), capsule(outside)]);
    assert_eq!(cloth.sphere_colliders, vec![sphere(body_copy)]);
    assert_eq!(cloth.resolved_capsule_sources, vec![capsule(body_copy)]);
    assert_eq!(cloth.resolved_sphere_sources, vec![sphere(outside)]);
    assert_eq!(
        world.get::<Cloth>(character).unwrap().capsule_colliders,
        vec![capsule(body), capsule(outside)]
    );
}

#[test]
fn accessors_read_the_defaults() {
    let cloth = Cloth::default();
    assert_eq!(cloth.stretch_stiffness(), 1.0);
    assert_eq!(cloth.bend_stiffness(), 0.0);
    assert_eq!(cloth.damping(), 0.0);
    assert_eq!(cloth.external_acceleration(), Vec3::ZERO);
    assert!(cloth.use_gravity());
    assert_eq!(cloth.gravity(), Vec3::new(0.0, -9.81, 0.0));
    assert_eq!(cloth.friction(), 0.0);
    assert_eq!(cloth.self_collision_distance(), 0.0);
    assert_eq!(cloth.world_collision_distance(), 0.0);
    assert_eq!(cloth.solver_frequency(), 10);
}

#[test]
fn builders_store_every_valid_value() {
    let cloth = Cloth::default()
        .with_stretch_stiffness(0.5)
        .and_then(|cloth| cloth.with_bend_stiffness(0.25))
        .and_then(|cloth| cloth.with_damping(0.125))
        .and_then(|cloth| cloth.with_external_acceleration(Vec3::new(1.0, 0.0, -1.0)))
        .and_then(|cloth| cloth.with_gravity(Vec3::new(0.0, -1.62, 0.0)))
        .and_then(|cloth| cloth.with_friction(0.75))
        .and_then(|cloth| cloth.with_self_collision_distance(0.02))
        .and_then(|cloth| cloth.with_world_collision_distance(0.01))
        .and_then(|cloth| cloth.with_solver_frequency(4))
        .expect("every value is in range")
        .with_use_gravity(false);

    assert_eq!(cloth.stretch_stiffness(), 0.5);
    assert_eq!(cloth.bend_stiffness(), 0.25);
    assert_eq!(cloth.damping(), 0.125);
    assert_eq!(cloth.external_acceleration(), Vec3::new(1.0, 0.0, -1.0));
    assert_eq!(cloth.gravity(), Vec3::new(0.0, -1.62, 0.0));
    assert_eq!(cloth.friction(), 0.75);
    assert_eq!(cloth.self_collision_distance(), 0.02);
    assert_eq!(cloth.world_collision_distance(), 0.01);
    assert_eq!(cloth.solver_frequency(), 4);
    assert!(!cloth.use_gravity());
}

#[test]
fn setters_reject_invalid_values_and_leave_the_cloth_unchanged() {
    let mut cloth = Cloth::default();
    let unit = |field, value| ClothConfigError::OutOfUnitInterval { field, value };
    let non_negative = |field, value| ClothConfigError::NegativeOrNonFinite { field, value };

    assert_eq!(cloth.set_stretch_stiffness(1.5), Err(unit("stretch stiffness", 1.5)));
    assert_eq!(cloth.set_bend_stiffness(-0.5), Err(unit("bend stiffness", -0.5)));
    assert_eq!(cloth.set_damping(2.0), Err(unit("damping", 2.0)));
    assert_eq!(cloth.set_friction(-1.0), Err(unit("friction", -1.0)));
    assert_eq!(
        cloth.set_self_collision_distance(-0.5),
        Err(non_negative("self collision distance", -0.5))
    );
    assert_eq!(
        cloth.set_world_collision_distance(-0.25),
        Err(non_negative("world collision distance", -0.25))
    );
    assert_eq!(
        cloth.set_external_acceleration(Vec3::new(f32::NAN, 0.0, 0.0)),
        Err(ClothConfigError::NonFiniteVec3 {
            field: "external acceleration"
        })
    );
    assert_eq!(
        cloth.set_gravity(Vec3::new(0.0, f32::INFINITY, 0.0)),
        Err(ClothConfigError::NonFiniteVec3 { field: "gravity" })
    );
    assert_eq!(
        cloth.set_solver_frequency(0),
        Err(ClothConfigError::ZeroSolverFrequency)
    );

    let untouched = Cloth::default();
    assert_eq!(cloth.stretch_stiffness(), untouched.stretch_stiffness());
    assert_eq!(cloth.bend_stiffness(), untouched.bend_stiffness());
    assert_eq!(cloth.damping(), untouched.damping());
    assert_eq!(cloth.friction(), untouched.friction());
    assert_eq!(cloth.self_collision_distance(), untouched.self_collision_distance());
    assert_eq!(cloth.world_collision_distance(), untouched.world_collision_distance());
    assert_eq!(cloth.external_acceleration(), untouched.external_acceleration());
    assert_eq!(cloth.gravity(), untouched.gravity());
    assert_eq!(cloth.solver_frequency(), untouched.solver_frequency());
}

#[test]
fn builders_pass_the_rejection_on() {
    assert!(matches!(
        Cloth::default().with_damping(f32::NAN),
        Err(ClothConfigError::OutOfUnitInterval { field: "damping", value }) if value.is_nan()
    ));
    assert_eq!(
        Cloth::default()
            .with_solver_frequency(0)
            .map(|cloth| cloth.solver_frequency()),
        Err(ClothConfigError::ZeroSolverFrequency)
    );
}
