use std::collections::BTreeSet;

use super::*;

fn set_names(registries: &[CrateRegistry]) -> BTreeSet<&'static str> {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter().map(|set| set.name))
        .collect()
}

fn variant_count(registries: &[CrateRegistry]) -> usize {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .map(|set| set.define_sets.len())
        .sum()
}

#[test]
fn render_only_selects_no_draw_shaders() {
    let registries = player_shader_registries(&["acacia-core", "acacia-rendering"]);
    // Shared graph resolves cover depth, motion, nearest-sample alpha and
    // the four packed color encodings, without scene draw shaders.
    assert_eq!(
        set_names(&registries),
        BTreeSet::from(["depth_resolve", "packed_color_resolve"])
    );
    assert_eq!(variant_count(&registries), 7);
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn minimal_2d_does_not_select_3d_or_optional_feature_shaders() {
    let registries =
        player_shader_registries(&["acacia-core", "acacia-rendering", "acacia-rendering2d"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from(["depth_resolve", "packed_color_resolve", "sprite"])
    );
    assert_eq!(variant_count(&registries), 11);
}

#[cfg(all(feature = "acacia-tilemap", feature = "acacia-lighting2d"))]
#[test]
fn lit_tiles_need_2d_lighting() {
    let lit =
        |packages: &[&str]| set_names(&player_shader_registries(packages)).contains("tilemap_lit");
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

#[cfg(feature = "acacia-tilemap")]
#[test]
fn tilemap_package_adds_only_its_shader_to_render2d() {
    let render2d = player_shader_registries(&["acacia-rendering", "acacia-rendering2d"]);
    let tilemap =
        player_shader_registries(&["acacia-rendering", "acacia-rendering2d", "acacia-tilemap"]);

    let added = set_names(&tilemap)
        .difference(&set_names(&render2d))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(added, BTreeSet::from(["tilemap"]));
    assert_eq!(variant_count(&tilemap), variant_count(&render2d) + 2);
}

#[cfg(feature = "acacia-terrain2d")]
#[test]
fn terrain2d_package_adds_only_its_four_painter_variants() {
    let render2d = player_shader_registries(&["acacia-rendering", "acacia-rendering2d"]);
    let terrain2d =
        player_shader_registries(&["acacia-rendering", "acacia-rendering2d", "acacia-terrain2d"]);
    let added = set_names(&terrain2d)
        .difference(&set_names(&render2d))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(added, BTreeSet::from(["terrain2d"]));
    assert_eq!(variant_count(&terrain2d), variant_count(&render2d) + 4);
}

#[cfg(feature = "acacia-post")]
#[test]
fn post_package_selects_the_shared_effects_without_the_3d_passes() {
    let registries =
        player_shader_registries(&["acacia-rendering", "acacia-rendering2d", "acacia-post"]);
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

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-tilemap",
    feature = "acacia-rendering3d",
    feature = "acacia-post",
    feature = "acacia-lighting2d",
    feature = "acacia-terrain3d",
    feature = "acacia-terrain2d",
    feature = "acacia-ui",
    feature = "acacia-particles2d",
    feature = "acacia-particles3d",
    feature = "acacia-environment3d",
    feature = "acacia-water"
))]
#[test]
fn all_render_capabilities_cover_the_whole_validation_corpus_once() {
    let registries = player_shader_registries(&[
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-tilemap",
        "acacia-rendering3d",
        "acacia-post",
        "acacia-lighting2d",
        "acacia-terrain3d",
        "acacia-terrain2d",
        "acacia-ui",
        "acacia-particles2d",
        "acacia-particles3d",
        "acacia-environment3d",
        "acacia-water",
    ]);
    let selected_count: usize = registries.iter().map(|(_, sets)| sets.len()).sum();
    let corpus_count: usize = crate::ENGINE_SHADER_REGISTRIES
        .iter()
        .map(|(_, sets)| sets.len())
        .sum();
    assert_eq!(
        set_names(&registries),
        set_names(crate::ENGINE_SHADER_REGISTRIES)
    );
    assert_eq!(selected_count, corpus_count);
}

#[cfg(feature = "acacia-environment3d")]
#[test]
fn environment_selects_its_atmosphere_tables_sky_and_capture_without_other_draw_shaders() {
    let registries = player_shader_registries(&["acacia-environment3d"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from([
            "cloud_capture",
            "cloud_composite",
            "cloud_resolve",
            "cloud_shadow_cache",
            "cloud_view",
            "physical_sky",
            "sky_capture_atmosphere",
            "sky_capture_cubemap",
            "sky_capture_sh",
            "sky_aerial_volume",
            "sky_multiscattering_lut",
            "sky_transmittance_lut",
            "sky_view_lut"
        ])
    );
    assert_eq!(variant_count(&registries), 13);
}

#[cfg(feature = "acacia-water")]
#[test]
fn water_selects_its_cascades_scene_copy_and_surface_without_other_draw_shaders() {
    let registries = player_shader_registries(&["acacia-water"]);
    assert_eq!(
        set_names(&registries),
        BTreeSet::from(["water_cascades", "water_scene", "water_surface"])
    );
    assert_eq!(variant_count(&registries), 4);
}
