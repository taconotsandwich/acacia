use super::*;
use acacia_api_desc::DescriptorKey;
use acacia_node::NodeComponentRegistry;

/// The particle system components this build registers: name and
/// descriptor key.
const EMITTERS: &[(&str, &str)] = &[
    #[cfg(feature = "particles3d")]
    (
        "CpuParticleSystem3D",
        "acacia.particles3d.CpuParticleSystem3D",
    ),
    #[cfg(feature = "particles3d")]
    (
        "GpuParticleSystem3D",
        "acacia.particles3d.GpuParticleSystem3D",
    ),
    #[cfg(feature = "particles2d")]
    (
        "CpuParticleSystem2D",
        "acacia.particles2d.CpuParticleSystem2D",
    ),
    #[cfg(feature = "particles2d")]
    (
        "GpuParticleSystem2D",
        "acacia.particles2d.GpuParticleSystem2D",
    ),
];

#[test]
fn registers_each_emitter_under_its_particle_key() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);

    for &(name, key) in EMITTERS {
        let descriptor = registry
            .get_by_descriptor_key(&DescriptorKey::new(key).unwrap())
            .unwrap_or_else(|| panic!("{name} resolves by {key}"));
        assert_eq!(descriptor.name, name);
    }
}

#[test]
fn descriptor_exposes_every_authored_field() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);

    for &(name, _) in EMITTERS {
        let descriptor = registry.get_by_name(name).unwrap();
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
                "seed",
                "seed_mode",
                "max_particles",
                "auto_play",
                "simulation_speed",
                "sorting_order",
                "finished_action",
                "parameters"
            ],
            "{name}"
        );
        // The descriptor carries a default factory (emitters implement Default).
        assert!(descriptor.default_fn.is_some());
    }
}

#[test]
fn registration_is_idempotent() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);
    // Re-running must not panic or duplicate.
    register_emitter_descriptors(&mut registry);
    for &(name, _) in EMITTERS {
        assert!(registry.get_by_name(name).is_some(), "{name}");
    }
}

#[test]
fn each_dimension_groups_its_cpu_and_gpu_systems_under_its_parent_key() {
    let mut registry = NodeComponentRegistry::new();
    register_emitter_descriptors(&mut registry);
    // Twice, so a re-registration is seen not to repeat a member.
    register_emitter_descriptors(&mut registry);

    #[cfg(feature = "particles3d")]
    assert_eq!(
        registry.group_members(&DescriptorKey::new("acacia.particles3d.ParticleSystem3D").unwrap()),
        ["CpuParticleSystem3D", "GpuParticleSystem3D"]
    );
    #[cfg(feature = "particles2d")]
    assert_eq!(
        registry.group_members(&DescriptorKey::new("acacia.particles2d.ParticleSystem2D").unwrap()),
        ["CpuParticleSystem2D", "GpuParticleSystem2D"]
    );
    for &(name, key) in EMITTERS {
        let descriptor = registry.get_by_name(name).unwrap();
        assert!(descriptor.component_descriptor.validate().is_ok(), "{name}");
        let group = key.replace("Cpu", "").replace("Gpu", "");
        let groups: Vec<&str> = descriptor
            .component_descriptor
            .groups
            .iter()
            .map(|group| group.key.as_str())
            .collect();
        assert_eq!(groups, [group.as_str()], "{name}");
    }
}
