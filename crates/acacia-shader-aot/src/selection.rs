use crate::CrateRegistry;

struct PlayerShaderGroup {
    /// Selected when every requirement holds, and a requirement holds when
    /// any of its packages is enabled.
    requirements: &'static [&'static [&'static str]],
    registry: CrateRegistry,
}

const PLAYER_SHADER_GROUPS: &[PlayerShaderGroup] = &[
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering"]],
        registry: (
            "acacia-render/shared",
            acacia_render::shader_registry::SHARED_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: (
            "acacia-render/render3d",
            acacia_render::shader_registry::RENDER3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: (
            "acacia-material/render3d",
            acacia_material::shader_registry::RENDER3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-post"]],
        registry: (
            "acacia-post/shared",
            acacia_post::shader_registry::SHARED_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering3d"]],
        registry: (
            "acacia-post/post3d",
            acacia_post::shader_registry::POST3D_VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-rendering2d"]],
        registry: ("acacia-render2d", acacia_render2d::SPRITE_SHADER_VARIANTS),
    },
    // The 2D layer draws scene-referred light into the `hdr` a 3D camera's
    // meshes or a 2D post chain's tone map reads.
    PlayerShaderGroup {
        requirements: &[
            &["acacia-rendering2d"],
            &["acacia-rendering3d", "acacia-post"],
        ],
        registry: (
            "acacia-render2d/scene-referred",
            acacia_render2d::SPRITE_SCENE_REFERRED_SHADER_VARIANTS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-lighting2d"]],
        registry: (
            "acacia-render2d/light2d",
            acacia_render2d::SPRITE_LIT_SHADER_VARIANTS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-tilemap"]],
        registry: (
            "acacia-tilemap",
            acacia_tilemap::TILEMAP_DISPLAY_SHADER_VARIANTS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-tilemap"], &["acacia-rendering3d", "acacia-post"]],
        registry: (
            "acacia-tilemap/scene-referred",
            acacia_tilemap::TILEMAP_SCENE_REFERRED_SHADER_VARIANTS,
        ),
    },
    // A lit 2D pass draws tiles among the lit sprites.
    PlayerShaderGroup {
        requirements: &[&["acacia-tilemap"], &["acacia-lighting2d"]],
        registry: (
            "acacia-tilemap/light2d",
            acacia_tilemap::TILEMAP_LIT_SHADER_VARIANTS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-lighting2d"]],
        registry: (
            "acacia-lighting2d",
            acacia_light2d::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-terrain3d"]],
        registry: ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-ui"]],
        registry: (
            "acacia-ui-paint",
            acacia_ui_paint::shader_registry::VARIANT_SETS,
        ),
    },
    PlayerShaderGroup {
        requirements: &[&["acacia-particles2d", "acacia-particles3d"]],
        registry: ("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS),
    },
];

/// Select the immutable shader registries reachable from a resolved engine-package set.
pub fn player_shader_registries<S: AsRef<str>>(enabled_packages: &[S]) -> Vec<CrateRegistry> {
    PLAYER_SHADER_GROUPS
        .iter()
        .filter(|group| {
            group.requirements.iter().all(|any_of| {
                any_of.iter().any(|required| {
                    enabled_packages
                        .iter()
                        .any(|enabled| enabled.as_ref() == *required)
                })
            })
        })
        .map(|group| group.registry)
        .collect()
}

#[cfg(test)]
#[path = "tests/selection/mod.rs"]
mod tests;
