use std::collections::BTreeSet;

use acacia_shader_groups::{CrateRegistry, ShaderRegistry};
use acacia_shader_test_support::set_names;

fn registries() -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    super::register(&mut registry);
    registry.registries
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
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
fn minimal_2d_does_not_select_3d_or_optional_feature_shaders() {
    let registries = select(&["acacia-core", "acacia-rendering", "acacia-rendering2d"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from([
            "color_matrix",
            "depth_resolve",
            "gizmo_line",
            "gizmo_marker",
            "gizmo_solid",
            "keyed_sort",
            "packed_color_resolve",
            "selection_outline",
            "separable_blur",
            "shadow",
            "sprite",
            "sprite_cull",
            "world_text",
        ])
    );
}

#[test]
fn lit_sprites_require_the_2d_lighting_package() {
    let mut registry = ShaderRegistry::default();
    super::register(&mut registry);
    assert_eq!(
        set_names(&acacia_shader_aot::player_shader_registries(
            &registry.groups,
            &["acacia-lighting2d"]
        )),
        BTreeSet::from(["sprite_lit", "sprite_world_lit"])
    );
}
