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
fn post_package_selects_the_shared_effects_without_the_3d_passes() {
    let registries = select(&["acacia-rendering", "acacia-rendering2d", "acacia-post"]);
    let names = set_names(&registries);
    assert!(names.is_superset(&BTreeSet::from([
        "anti_aliasing",
        "bloom_f16",
        "bloom_f32",
        "color_grading",
        "fullscreen_tonemap",
        "post_composite",
    ])));
    assert!(
        names
            .iter()
            .all(|name| !name.starts_with("ssao") && !name.starts_with("ssr"))
    );
}

#[test]
fn depth_consuming_passes_require_the_3d_render_path() {
    assert_eq!(
        set_names(&select(&["acacia-rendering3d"])),
        BTreeSet::from([
            "depth_copy",
            "depth_of_field",
            "exposure_histogram",
            "hiz_build",
            "ssao_blur",
            "ssao_temporal",
            "ssao_history_copy",
            "ssr_history_copy",
            "ssr_temporal",
            "volumetric_cluster_params",
            "volumetric_scatter",
            "volumetric_integrate",
            "atmosphere_apply",
            "motion_blur",
            "temporal_aa",
            "ssao_f16",
            "ssao_f32",
            "ssr_f16",
            "ssr_f32"
        ])
    );
    assert_eq!(
        set_names(&select(&["acacia-post"])),
        BTreeSet::from([
            "anti_aliasing",
            "bloom_f16",
            "bloom_f32",
            "color_grading",
            "fullscreen_tonemap",
            "post_composite"
        ])
    );
}

mod light_layout;
