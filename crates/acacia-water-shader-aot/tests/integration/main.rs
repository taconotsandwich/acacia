use std::collections::BTreeSet;

use acacia_shader_groups::{CrateRegistry, ShaderRegistry};
use acacia_shader_test_support::{set_names, variant_count};

fn registries() -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    acacia_water_shader_aot::register(&mut registry);
    registry.registries
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    acacia_water_shader_aot::register(&mut registry);
    acacia_shader_aot::player_shader_registries(&registry.groups, packages)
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
fn water_selects_its_cascades_scene_copy_and_surface_without_other_draw_shaders() {
    let registries = select(&["acacia-water"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from(["water_cascades", "water_scene", "water_surface"])
    );
    assert_eq!(variant_count(&registries), 4);
}

mod metal_abi;
