use std::collections::BTreeSet;

use super::SHADER_GROUPS;
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::{set_names, variant_count};

fn registries() -> Vec<CrateRegistry> {
    acacia_shader_test_support::registries(SHADER_GROUPS)
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    let mut groups = acacia_rendering_shader_aot::SHADER_GROUPS.to_vec();
    groups.extend_from_slice(acacia_rendering2d_shader_aot::SHADER_GROUPS);
    groups.extend_from_slice(SHADER_GROUPS);
    acacia_shader_test_support::selected_registries(&groups, packages)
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
fn terrain2d_package_adds_only_its_four_painter_variants() {
    let render2d = select(&["acacia-rendering", "acacia-rendering2d"]);
    let terrain2d = select(&["acacia-rendering", "acacia-rendering2d", "acacia-terrain2d"]);
    let added = set_names(&terrain2d)
        .difference(&set_names(&render2d))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(added, BTreeSet::from(["terrain2d"]));
    assert_eq!(variant_count(&terrain2d), variant_count(&render2d) + 4);
}
