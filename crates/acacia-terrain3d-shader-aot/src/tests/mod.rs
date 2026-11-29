use std::collections::BTreeSet;

use super::SHADER_GROUPS;
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::set_names;

fn registries() -> Vec<CrateRegistry> {
    acacia_shader_test_support::registries(SHADER_GROUPS)
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    acacia_shader_test_support::selected_registries(SHADER_GROUPS, packages)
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
    acacia_shader_test_support::light_layout::light_declaring_sets(&registries());
}

#[test]
fn unrelated_packages_select_no_shaders() {
    assert!(select(&[]).is_empty());
    assert!(select(&["unrelated-package"]).is_empty());
}

#[test]
fn terrain3d_selects_only_its_surface_shadow_and_debug_passes() {
    assert_eq!(
        set_names(&select(&["acacia-terrain3d"])),
        BTreeSet::from([
            "terrain_forward",
            "terrain_gbuffer",
            "terrain_shadow",
            "terrain_debug"
        ])
    );
}

mod pbr_shading;
