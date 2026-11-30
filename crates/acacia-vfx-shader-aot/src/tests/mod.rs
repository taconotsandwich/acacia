use std::collections::BTreeSet;

use acacia_shader_groups::{CrateRegistry, ShaderRegistry};
use acacia_shader_test_support::{set_names, variant_count};

fn registries() -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    super::register(&mut registry);
    registry.registries
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    super::register(&mut registry);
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
fn either_particle_package_selects_every_particle_shader_once() {
    let expected = BTreeSet::from([
        "vfx_particle_spawn",
        "vfx_particle_sim",
        "vfx_particle_compact",
        "vfx_particle_events",
        "vfx_particle_sort",
        "vfx_particle_collision",
        "vfx_draw_gpu",
        "vfx_billboard",
        "vfx_output_depth",
    ]);
    for packages in [
        &["acacia-particles2d"][..],
        &["acacia-particles3d"][..],
        &["acacia-particles2d", "acacia-particles3d"][..],
    ] {
        let selected = select(packages);
        assert_eq!(set_names(&selected), expected);
        assert_eq!(variant_count(&selected), 10);
        assert_eq!(selected.len(), 1);
    }
}
