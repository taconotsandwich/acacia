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
fn shared_render_selects_resolves_and_gizmo_shaders() {
    let registries = select(&["acacia-core", "acacia-rendering"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from([
            "gizmo_line",
            "gizmo_marker",
            "gizmo_solid",
            "selection_outline",
            "depth_resolve",
            "keyed_sort",
            "packed_color_resolve",
            "separable_blur",
            "color_matrix",
            "shadow",
            "world_text",
        ])
    );
}

#[test]
fn gizmo_shaders_are_installed_without_3d_render_path() {
    let registries = select(&["acacia-rendering"]);
    let names = set_names(&registries);
    assert!(names.contains("gizmo_line"));
    assert!(names.contains("gizmo_marker"));
    assert!(names.contains("gizmo_solid"));
}
