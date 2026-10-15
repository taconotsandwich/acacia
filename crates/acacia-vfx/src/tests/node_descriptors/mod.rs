use super::*;
use acacia_api_desc::DescriptorKey;
use acacia_node::NodeComponentRegistry;

#[test]
fn registers_both_emitters_under_particle_keys() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);

    let key_3d = DescriptorKey::new("acacia.particles3d.ParticleSystem3D").unwrap();
    let key_2d = DescriptorKey::new("acacia.particles2d.ParticleSystem2D").unwrap();

    let d3 = registry
        .get_by_descriptor_key(&key_3d)
        .expect("3D emitter descriptor resolves by acacia.particles3d.ParticleSystem3D");
    assert_eq!(d3.name, "ParticleSystem3D");
    let d2 = registry
        .get_by_descriptor_key(&key_2d)
        .expect("2D emitter descriptor resolves by acacia.particles2d.ParticleSystem2D");
    assert_eq!(d2.name, "ParticleSystem2D");
}

#[test]
fn descriptor_exposes_every_authored_field() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);

    let descriptor = registry.get_by_name("ParticleSystem3D").unwrap();
    let names: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "effect",
            "backend",
            "seed",
            "seed_mode",
            "max_particles",
            "auto_play",
            "simulation_speed",
            "sorting_order",
            "finished_action",
            "parameters"
        ]
    );
    // The descriptor carries a default factory (emitters implement Default).
    assert!(descriptor.default_fn.is_some());
}

#[test]
fn registration_is_idempotent() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);
    // Re-running must not panic or duplicate.
    register_emitter_descriptors(&mut registry);
    assert!(registry.get_by_name("ParticleSystem3D").is_some());
    assert!(registry.get_by_name("ParticleSystem2D").is_some());
}
