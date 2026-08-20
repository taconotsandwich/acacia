use super::*;

#[test]
fn cloning_inherited_disabled_child_as_root_resets_derived_state() {
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, parent);
    world.set_active(parent, false);
    assert!(!world.is_active_in_hierarchy(child));

    let cloned = world
        .clone_entity_recursive(child, None)
        .expect("live child clones");

    assert!(world.get_component::<Parent>(cloned).is_none());
    assert!(world.get_component::<DisabledByParent>(cloned).is_none());
    assert!(world.is_active_in_hierarchy(cloned));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn recursive_clone_with_transform_3d_overrides_only_root_position_and_rotation() {
    let mut world = setup_world();
    world.register_clonable_component::<LocalTransform3D>("LocalTransform3D");
    let source_transform = LocalTransform3D {
        position: glam::Vec3::new(1.0, 2.0, 3.0),
        rotation: glam::Quat::from_rotation_x(0.25),
        scale: glam::Vec3::new(2.0, 3.0, 4.0),
    };
    let source = world.spawn();
    world.add_component(source, source_transform);
    let position = glam::Vec3::new(5.0, 6.0, 7.0);
    let rotation = glam::Quat::from_rotation_y(0.75);

    let cloned = world
        .clone_entity_recursive_with_transform_3d(source, None, position, rotation)
        .expect("live source clones");
    let cloned_transform = world
        .get_component::<LocalTransform3D>(cloned)
        .expect("clone retains local transform");

    assert_eq!(cloned_transform.position, position);
    assert_eq!(cloned_transform.rotation, rotation);
    assert_eq!(cloned_transform.scale, source_transform.scale);
    assert_eq!(
        world.get_component::<LocalTransform3D>(source).as_deref(),
        Some(&source_transform)
    );
}
