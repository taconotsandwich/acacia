use acacia_shader_groups::ShaderGroup;

use crate::CrateRegistry;

/// The shader groups of every package. Temporary: one line per package's
/// shader crate until player bakes select the groups another way.
const PACKAGE_SHADER_GROUPS: &[&[ShaderGroup]] = &[UNMOVED_SHADER_GROUPS];

/// The groups whose package has no shader crate yet.
const UNMOVED_SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-render/shared",
        requires: &["acacia-rendering"],
        sets: acacia_render::shader_registry::SHARED_VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-render/render3d",
        requires: &["acacia-rendering3d"],
        sets: acacia_render::shader_registry::RENDER3D_VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-render3d",
        requires: &["acacia-rendering3d"],
        sets: acacia_render3d::shader_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-light3d",
        requires: &["acacia-rendering3d"],
        sets: acacia_light3d::shader_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-line",
        requires: &["acacia-rendering3d"],
        sets: acacia_line::shader_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-material/render3d",
        requires: &["acacia-rendering3d"],
        sets: acacia_material::shader_registry::RENDER3D_VARIANT_SETS,
    },
    #[cfg(feature = "acacia-post")]
    ShaderGroup {
        name: "acacia-post/shared",
        requires: &["acacia-post"],
        sets: acacia_post::shader_registry::SHARED_VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering3d")]
    ShaderGroup {
        name: "acacia-post/post3d",
        requires: &["acacia-rendering3d"],
        sets: acacia_post::shader_registry::POST3D_VARIANT_SETS,
    },
    #[cfg(feature = "acacia-rendering2d")]
    ShaderGroup {
        name: "acacia-render2d",
        requires: &["acacia-rendering2d"],
        sets: acacia_render2d::SPRITE_SHADER_VARIANTS,
    },
    #[cfg(feature = "acacia-lighting2d")]
    ShaderGroup {
        name: "acacia-render2d/light2d",
        requires: &["acacia-lighting2d"],
        sets: acacia_render2d::SPRITE_LIT_SHADER_VARIANTS,
    },
    #[cfg(feature = "acacia-tilemap")]
    ShaderGroup {
        name: "acacia-tilemap",
        requires: &["acacia-tilemap"],
        sets: acacia_tilemap::TILEMAP_DISPLAY_SHADER_VARIANTS,
    },
    // A lit 2D pass draws tiles among the lit sprites.
    #[cfg(all(feature = "acacia-tilemap", feature = "acacia-lighting2d"))]
    ShaderGroup {
        name: "acacia-tilemap/light2d",
        requires: &["acacia-tilemap", "acacia-lighting2d"],
        sets: acacia_tilemap::TILEMAP_LIT_SHADER_VARIANTS,
    },
    #[cfg(feature = "acacia-lighting2d")]
    ShaderGroup {
        name: "acacia-lighting2d",
        requires: &["acacia-lighting2d"],
        sets: acacia_light2d::shader_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-terrain3d")]
    ShaderGroup {
        name: "acacia-terrain3d",
        requires: &["acacia-terrain3d"],
        sets: acacia_terrain::TERRAIN_SHADER_VARIANTS,
    },
    #[cfg(feature = "acacia-terrain2d")]
    ShaderGroup {
        name: "acacia-terrain2d",
        requires: &["acacia-terrain2d"],
        sets: acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS,
    },
    #[cfg(feature = "acacia-ui")]
    ShaderGroup {
        name: "acacia-ui-paint",
        requires: &["acacia-ui"],
        sets: acacia_ui_paint::shader_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-environment3d")]
    ShaderGroup {
        name: "acacia-environment",
        requires: &["acacia-environment3d"],
        sets: crate::environment_registry::VARIANT_SETS,
    },
    #[cfg(feature = "acacia-water")]
    ShaderGroup {
        name: "acacia-water",
        requires: &["acacia-water"],
        sets: crate::water_registry::VARIANT_SETS,
    },
];

/// The particle shaders, selected by either particle package. Temporary:
/// acacia-vfx belongs to both packages and neither requires the other, so
/// these shaders wait for one owning package before they get a group.
const PARTICLE_SHADERS: &[(&[&str], CrateRegistry)] = &[
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    (
        &["acacia-particles2d", "acacia-particles3d"],
        ("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS),
    ),
];

/// Select the immutable shader registries reachable from a resolved engine-package set.
pub fn player_shader_registries<S: AsRef<str>>(enabled_packages: &[S]) -> Vec<CrateRegistry> {
    let groups = PACKAGE_SHADER_GROUPS
        .iter()
        .flat_map(|groups| groups.iter())
        .filter(|group| group.selected_by(enabled_packages))
        .map(|group| (group.name, group.sets));
    let particles = PARTICLE_SHADERS
        .iter()
        .filter(|(any_of, _)| {
            any_of.iter().any(|package| {
                enabled_packages
                    .iter()
                    .any(|enabled| enabled.as_ref() == *package)
            })
        })
        .map(|(_, registry)| *registry);
    groups.chain(particles).collect()
}

#[cfg(test)]
#[path = "tests/selection/mod.rs"]
mod tests;
