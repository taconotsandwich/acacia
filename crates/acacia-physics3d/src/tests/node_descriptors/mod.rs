use super::*;

#[test]
fn physics_descriptors_use_physics3d_keys() {
    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor(&mut registry);
    register_collider_props_descriptor(&mut registry);
    register_rigidbody_descriptor(&mut registry);
    register_character_controller_descriptor(&mut registry);

    for key in [
        "acacia.physics3d.Collider3D",
        "acacia.physics3d.ColliderProps3D",
        "acacia.physics3d.Rigidbody3D",
        "acacia.physics3d.CharacterController3D",
    ] {
        let key = desc::DescriptorKey::new(key).unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }
}
