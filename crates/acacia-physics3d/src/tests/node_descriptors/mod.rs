mod joint;

use super::*;

#[test]
fn physics_descriptors_use_physics3d_keys() {
    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor_3d(&mut registry);
    register_rigidbody_descriptor_3d(&mut registry);
    register_character_controller_descriptor_3d(&mut registry);

    for key in [
        "acacia.physics3d.Collider3D",
        "acacia.physics3d.Rigidbody3D",
        "acacia.physics3d.CharacterController3D",
    ] {
        let key = desc::DescriptorKey::new(key).unwrap();
        assert!(registry.get_by_descriptor_key(&key).is_some());
    }
}

#[test]
fn the_collider_descriptor_holds_the_shape_table_and_the_shared_properties() {
    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor_3d(&mut registry);
    let key = desc::DescriptorKey::new("acacia.physics3d.Collider3D").unwrap();
    let descriptor = registry.get_by_descriptor_key(&key).expect("collider descriptor");
    let names: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "shape",
            "is_trigger",
            "friction",
            "restitution",
            "friction_combine",
            "restitution_combine",
            "filter",
            "offset",
            "density",
            "contact_skin",
        ]
    );
}
