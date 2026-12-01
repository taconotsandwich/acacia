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
fn render_only_selects_no_draw_shaders() {
    let registries = select(&["acacia-core", "acacia-rendering"]);
    // Shared graph resolves cover depth, motion, nearest-sample alpha and
    // the four packed color encodings, without scene draw shaders.
    assert_eq!(
        set_names(&registries),
        BTreeSet::from([
            "depth_resolve",
            "packed_color_resolve",
            "separable_blur",
            "color_matrix",
            "shadow",
        ])
    );
    assert_eq!(variant_count(&registries), 10);
}

#[test]
fn immediate_draws_require_the_3d_render_path() {
    assert_eq!(
        set_names(&select(&["acacia-rendering3d"])),
        BTreeSet::from(["immediate"])
    );
    assert_eq!(variant_count(&select(&["acacia-rendering3d"])), 1);
}
