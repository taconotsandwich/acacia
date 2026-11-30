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
fn ui_selects_only_its_paint_and_compositing_passes() {
    assert_eq!(
        set_names(&select(&["acacia-ui"])),
        BTreeSet::from([
            "ui_path",
            "ui_rect",
            "ui_text",
            "ui_shadow",
            "ui_image",
            "ui_gradient",
            "ui_composite",
            "ui_clip_mask"
        ])
    );
}
