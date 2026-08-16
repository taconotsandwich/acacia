use crate::CrateRegistry;

struct PlayerShaderGroup {
    enabled_by_any: &'static [&'static str],
    registry: CrateRegistry,
}

const PLAYER_SHADER_GROUPS: &[PlayerShaderGroup] = &[
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering"],
        registry: (
            "acacia-render/shared",
            acacia_render::shader_registry::SHARED_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: (
            "acacia-render/render3d",
            acacia_render::shader_registry::RENDER3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: (
            "acacia-material/render3d",
            acacia_material::shader_registry::RENDER3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-post"],
        registry: (
            "acacia-post/shared",
            acacia_post::shader_registry::SHARED_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering3d"],
        registry: (
            "acacia-post/post3d",
            acacia_post::shader_registry::POST3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-rendering2d"],
        registry: ("acacia-render2d", acacia_render2d::SPRITE_SHADER_VARIANTS),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-lighting2d"],
        registry: (
            "acacia-render2d/light2d",
            acacia_render2d::SPRITE_LIT_SHADER_VARIANTS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-tilemap"],
        registry: ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-lighting2d"],
        registry: (
            "acacia-lighting2d",
            acacia_light2d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-terrain3d"],
        registry: ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-ui"],
        registry: (
            "acacia-ui-paint",
            acacia_ui_paint::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        enabled_by_any: &["acacia-particles2d", "acacia-particles3d"],
        registry: ("acacia-vfx", acacia_vfx::SHADER_VARIANT_SETS),
    },
];

/// Select the immutable shader registries reachable from a resolved engine-package set.
pub fn player_shader_registries<S: AsRef<str>>(enabled_packages: &[S]) -> Vec<CrateRegistry> {
    PLAYER_SHADER_GROUPS
        .iter()
        .filter(|group| {
            group.enabled_by_any.iter().any(|required| {
                enabled_packages
                    .iter()
                    .any(|enabled| enabled.as_ref() == *required)
            })
        })
        .map(|group| group.registry)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::ENGINE_SHADER_REGISTRIES;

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
        assert!(set_names(&registries).is_empty());
        assert_eq!(variant_count(&registries), 0);
    }

    #[test]
    fn minimal_2d_does_not_select_3d_or_optional_feature_shaders() {
        let registries =
            player_shader_registries(&["acacia-core", "acacia-rendering", "acacia-rendering2d"]);
        assert_eq!(set_names(&registries), BTreeSet::from(["sprite"]));
        assert_eq!(variant_count(&registries), 2);
    }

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
        assert!(names
            .iter()
            .all(|name| !name.starts_with("ssao") && !name.starts_with("ssr")));
    }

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
            "acacia-ui",
            "acacia-particles2d",
            "acacia-particles3d",
        ]);
        let selected_count: usize = registries.iter().map(|(_, sets)| sets.len()).sum();
        let corpus_count: usize = ENGINE_SHADER_REGISTRIES
            .iter()
            .map(|(_, sets)| sets.len())
            .sum();
        assert_eq!(set_names(&registries), set_names(ENGINE_SHADER_REGISTRIES));
        assert_eq!(selected_count, corpus_count);
    }
}
