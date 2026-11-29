use std::collections::BTreeSet;

use super::SHADER_GROUPS;
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::{set_names, variant_count};

fn registries() -> Vec<CrateRegistry> {
    acacia_shader_test_support::registries(SHADER_GROUPS)
}

fn select(packages: &[&str]) -> Vec<CrateRegistry> {
    let mut groups = acacia_rendering_shader_aot::SHADER_GROUPS.to_vec();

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
fn minimal_2d_does_not_select_3d_or_optional_feature_shaders() {
    let registries = select(&["acacia-core", "acacia-rendering", "acacia-rendering2d"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from(["depth_resolve", "packed_color_resolve", "sprite"])
    );
    assert_eq!(variant_count(&registries), 11);
}

#[test]
fn lit_sprites_require_the_2d_lighting_package() {
    assert_eq!(
        set_names(&acacia_shader_test_support::selected_registries(
            SHADER_GROUPS,
            &["acacia-lighting2d"]
        )),
        BTreeSet::from(["sprite_lit", "sprite_world_lit"])
    );
}
