use acacia_shader::ShaderVariantSet;
use acacia_shader_groups::ShaderGroup;

const GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "fixture",
    requires: &[&["fixture"]],
    sets: &[ShaderVariantSet {
        name: "triangle",
        root_path: "triangle.wgsl",
        root_source: "@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }",
        includes: &[],
        define_sets: &[&[]],
    }],
}];

#[test]
fn selected_fixture_validates_and_bakes_both_backends() {
    assert!(acacia_shader_aot::player_shader_registries(GROUPS, &["unrelated"]).is_empty());
    let registries = acacia_shader_aot::player_shader_registries(GROUPS, &["fixture", "fixture"]);
    assert_eq!(
        crate::set_names(&registries),
        std::collections::BTreeSet::from(["triangle"])
    );
    assert_eq!(crate::variant_count(&registries), 1);
    crate::assert_registries_bake!(acacia_shader_aot, &registries);
}

#[test]
fn fixture_emission_round_trips_every_artifact_and_reflection() {
    let registries = GROUPS
        .iter()
        .map(|group| (group.name, group.sets))
        .collect::<Vec<_>>();
    crate::assert_registries_emit!(acacia_shader_aot, &registries);
}
