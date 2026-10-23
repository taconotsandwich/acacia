use super::*;

/// Every registered variant of every set composes and naga-validates
/// through the shared AOT harness (imports resolve and the composed WGSL
/// parses and fully validates).
#[test]
fn every_registered_variant_validates() {
    for set in SHADER_VARIANT_SETS {
        let variants = acacia_shader::validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(variants.len(), set.define_sets.len());
    }
}

#[test]
fn registry_entries_are_unique() {
    let mut names: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), SHADER_VARIANT_SETS.len(), "duplicate names");

    let mut roots: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.root_path).collect();
    roots.sort_unstable();
    roots.dedup();
    assert_eq!(roots.len(), SHADER_VARIANT_SETS.len(), "duplicate roots");
}

/// Particle programs are interpreted at runtime; packed content adds no variants.
#[test]
fn every_module_compiles_once_without_defines() {
    let library = crate::test_support::shader_library();
    let mut names = std::collections::BTreeSet::new();
    for (key, _) in library
        .iter()
        .filter(|(key, _)| key.shader != "vfx_output_depth")
    {
        assert!(key.defines.is_empty(), "{} has no defines", key.shader);
        assert!(names.insert(&key.shader), "{} is baked once", key.shader);
    }
    assert_eq!(names.len(), 8);
}

/// The registry names exactly the packages the runtime loads.
#[test]
fn registry_names_the_runtime_packages() {
    let library = crate::test_support::shader_library();
    let names: Vec<_> = library
        .iter()
        .map(|(key, _)| key.shader.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(
        names,
        [
            "vfx_billboard",
            "vfx_draw_gpu",
            "vfx_output_depth",
            "vfx_particle_collision",
            "vfx_particle_compact",
            "vfx_particle_events",
            "vfx_particle_sim",
            "vfx_particle_sort",
            "vfx_particle_spawn",
        ]
    );
}
