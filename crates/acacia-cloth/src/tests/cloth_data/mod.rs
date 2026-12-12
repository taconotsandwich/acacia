use super::*;

#[test]
fn component_name_matches_3d_public_api() {
    assert_eq!(ClothData::name(), "Cloth");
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
        ClothData {
            capsule_colliders: vec![capsule(body), capsule(outside)],
            sphere_colliders: vec![sphere(body)],
            resolved_capsule_sources: vec![capsule(body)],
            resolved_sphere_sources: vec![sphere(outside)],
            ..ClothData::default()
        },
    );

    let copy = world
        .clone_entity_recursive(character, None)
        .expect("live character clones");

    let body_copy = world.get::<Children>(copy).expect("the copy has the body").0[0];
    let cloth = world.get::<ClothData>(copy).expect("the copy keeps its cloth");
    assert_eq!(cloth.capsule_colliders, vec![capsule(body_copy), capsule(outside)]);
    assert_eq!(cloth.sphere_colliders, vec![sphere(body_copy)]);
    assert_eq!(cloth.resolved_capsule_sources, vec![capsule(body_copy)]);
    assert_eq!(cloth.resolved_sphere_sources, vec![sphere(outside)]);
    assert_eq!(
        world.get::<ClothData>(character).unwrap().capsule_colliders,
        vec![capsule(body), capsule(outside)]
    );
}
