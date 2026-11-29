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
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_rendering2d_shader_aot::register(&mut registry);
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
fn lit_tiles_need_2d_lighting() {
    let lit = |packages: &[&str]| set_names(&select(packages)).contains("tilemap_lit");
    assert!(!lit(&[
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-tilemap",
    ]));
    assert!(!lit(&[
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-lighting2d",
    ]));
    assert!(lit(&[
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-tilemap",
        "acacia-lighting2d",
    ]));
}

#[test]
fn tilemap_package_adds_only_its_shader_to_render2d() {
    let render2d = select(&["acacia-rendering", "acacia-rendering2d"]);
    let tilemap = select(&["acacia-rendering", "acacia-rendering2d", "acacia-tilemap"]);

    let added = set_names(&tilemap)
        .difference(&set_names(&render2d))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(added, BTreeSet::from(["tilemap"]));
    assert_eq!(variant_count(&tilemap), variant_count(&render2d) + 2);
}
