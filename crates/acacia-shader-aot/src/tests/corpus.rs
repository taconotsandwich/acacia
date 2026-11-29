use acacia_shader_groups::CrateRegistry;

use crate::ENGINE_SHADER_REGISTRIES;
use acacia_shader_test_support::light_layout::light_declaring_sets;

pub(super) fn package_registries(names: &[&str]) -> Vec<CrateRegistry> {
    let registries: Vec<_> = ENGINE_SHADER_REGISTRIES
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

#[cfg(feature = "acacia-rendering3d")]
mod rendering3d {
    use acacia_shader_groups::CrateRegistry;

    fn registries() -> Vec<CrateRegistry> {
        super::package_registries(&[
            "acacia-light3d",
            "acacia-line",
            "acacia-material",
            "acacia-render3d",
        ])
    }

    #[test]
    fn validates_and_bakes_for_wgpu_and_ash() {
        acacia_shader_test_support::assert_registries_bake!(crate, &registries());
    }

    #[test]
    fn emits_msl_and_spirv_with_reflection() {
        acacia_shader_test_support::assert_registries_emit!(crate, &registries());
    }

    #[test]
    fn light_records_match_the_uploaded_layout() {
        super::light_declaring_sets(&registries());
    }
}
