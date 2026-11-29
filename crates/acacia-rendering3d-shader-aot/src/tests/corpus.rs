use acacia_shader_groups::{CrateRegistry, ShaderRegistry};
use acacia_shader_test_support::light_layout::light_declaring_sets;

pub(super) fn package_registries(names: &[&str]) -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    crate::register(&mut registry);
    let registries: Vec<_> = registry
        .registries
        .iter()
        .filter(|(name, _)| names.contains(name))
        .copied()
        .collect();
    assert_eq!(
        registries.len(),
        names.len(),
        "every named registry is registered: {names:?}"
    );
    registries
}

fn registries() -> Vec<CrateRegistry> {
    package_registries(&[
        "acacia-light3d",
        "acacia-line",
        "acacia-material",
        "acacia-render3d",
    ])
}

#[test]
fn validates_and_bakes_for_wgpu_and_ash() {
    acacia_shader_test_support::assert_registries_bake!(acacia_shader_aot, &registries());
}

#[test]
fn emits_msl_and_spirv_with_reflection() {
    acacia_shader_test_support::assert_registries_emit!(acacia_shader_aot, &registries());
}

#[test]
fn light_records_match_the_uploaded_layout() {
    light_declaring_sets(&registries());
}
