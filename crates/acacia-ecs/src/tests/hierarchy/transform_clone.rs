use super::*;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;

#[test]
fn cloning_inherited_disabled_child_as_root_resets_derived_state() {
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    let parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, parent);
    world.set_active(parent, false);
    assert!(!world.is_active_in_hierarchy(child));

    let cloned = world.clone_entity_recursive(child, None).expect("live child clones");

    assert!(world.get_component::<Parent>(cloned).is_none());
    assert!(!world.is_disabled_by_parent(cloned));
    assert!(world.is_active_in_hierarchy(cloned));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn recursive_clone_with_transform_3d_overrides_only_root_position_and_rotation() {
    let mut world = setup_world();
    world.register_component::<Transform3D>("Transform3D");
    let source_transform = Transform3D {
        position: Vector3::new(1.0, 2.0, 3.0),
        rotation: glam::Quat::from_rotation_x(0.25).to_script(),
        scale: Vector3::new(2.0, 3.0, 4.0),
    };
    let source = world.spawn();
    world.add_component(source, source_transform);
    let position = glam::Vec3::new(5.0, 6.0, 7.0);
    let rotation = glam::Quat::from_rotation_y(0.75);

    let cloned = world
        .clone_entity_recursive_with_transform_3d(source, None, position.to_script(), rotation.to_script())
        .expect("live source clones");
    let cloned_transform = world
        .get_component::<Transform3D>(cloned)
        .expect("clone retains local transform");

    assert_eq!(cloned_transform.position, position.to_script());
    assert_eq!(cloned_transform.rotation, rotation.to_script());
    assert_eq!(cloned_transform.scale, source_transform.scale);
    assert_eq!(
        world.get_component::<Transform3D>(source).as_deref(),
        Some(&source_transform)
    );
}
