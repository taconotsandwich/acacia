//! Declarative registry of every WGSL shader variant this crate can hand to
//! the GPU.
//!
//! Each [`ShaderVariantSet`] pins one root module, its full `#import`
//! closure, and every define set the runtime pipelines request. The runtime
//! composition helper ([`compose`]) builds its preprocessor input from the
//! same entries, so the shipped shader text cannot drift from what is
//! registered here — and an ahead-of-time pack step can compile exactly
//! [`SHADER_VARIANT_SETS`].
//!
//! The define sets mirror the pipeline call sites:
//! - `lit/pipeline.rs` (`LitPipelineRes::new`): baseline, `FORWARD_PLUS`,
//!   `LOD_CROSSFADE`, `FORWARD_PLUS`+`LOD_CROSSFADE`, and the slice-5
//!   `GPU_DRIVEN_INSTANCING`+`BINDLESS` pipeline.
//! - `unlit/pipeline.rs` (`UnlitPipelineRes::new`): baseline,
//!   `GPU_DRIVEN_INSTANCING`, `GPU_DRIVEN_INSTANCING`+`BINDLESS`.
//! - `pbr/pipeline.rs` (`PbrPipelineRes::new`): baseline, `LOD_CROSSFADE`.
//! - `pbr/deferred.rs` (`DeferredLightingPipelineRes::new`): baseline,
//!   `HAS_IBL`, `HAS_SHADOWS`, `HAS_IBL`+`HAS_SHADOWS`.
//! - `stylized/pipeline.rs` (`StylizedPipelineRes::new`): baseline,
//!   `LOD_CROSSFADE`.
//! - Everything else is a static single-variant module (`includes: &[]`
//!   only where the root has no `#import`s, `define_sets: &[&[]]`).

use std::collections::BTreeSet;

use acacia_shader::{preprocess, InMemorySourceProvider, ShaderVariantSet};

/// Embedded (minified) source text for one canonical shader path.
macro_rules! embedded {
    ($path:literal) => {
        include_str!(concat!(env!("OUT_DIR"), "/", $path))
    };
}

/// `(canonical path, embedded source)` include pair for one shader path.
macro_rules! include_pair {
    ($path:literal) => {
        ($path, embedded!($path))
    };
}

/// Forward lit shader (`LitMaterial`), compiled by `LitPipelineRes::new`.
pub const LIT_FORWARD: ShaderVariantSet = ShaderVariantSet {
    name: "lit_forward",
    root_path: "shaders/lit/forward.wgsl",
    root_source: embedded!("shaders/lit/forward.wgsl"),
    includes: &[
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/math.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
    ],
    define_sets: &[
        &[],
        &["FORWARD_PLUS"],
        &["LOD_CROSSFADE"],
        &["FORWARD_PLUS", "LOD_CROSSFADE"],
        &["GPU_DRIVEN_INSTANCING", "BINDLESS"],
    ],
};

/// Forward unlit shader (`UnlitMaterial`), compiled by `UnlitPipelineRes::new`.
pub const UNLIT_FORWARD: ShaderVariantSet = ShaderVariantSet {
    name: "unlit_forward",
    root_path: "shaders/unlit/unlit.wgsl",
    root_source: embedded!("shaders/unlit/unlit.wgsl"),
    includes: &[
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[
        &[],
        &["GPU_DRIVEN_INSTANCING"],
        &["GPU_DRIVEN_INSTANCING", "BINDLESS"],
    ],
};

/// PBR gbuffer geometry shader, compiled by `PbrPipelineRes::new`.
pub const PBR_GBUFFER: ShaderVariantSet = ShaderVariantSet {
    name: "pbr_gbuffer",
    root_path: "shaders/pbr/gbuffer.wgsl",
    root_source: embedded!("shaders/pbr/gbuffer.wgsl"),
    includes: &[
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/math.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
        include_pair!("shaders/pbr/brdf.wgsl"),
        include_pair!("shaders/pbr/gbuffer_material.wgsl"),
        include_pair!("shaders/pbr/gbuffer_lighting.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
    ],
    define_sets: &[&[], &["LOD_CROSSFADE"]],
};

/// Deferred lighting fullscreen shader, compiled by
/// `DeferredLightingPipelineRes::new` (shadow variants only when the device
/// supports cube-array shadow sampling).
pub const PBR_DEFERRED_LIGHTING: ShaderVariantSet = ShaderVariantSet {
    name: "pbr_deferred_lighting",
    root_path: "shaders/pbr/lighting.wgsl",
    root_source: embedded!("shaders/pbr/lighting.wgsl"),
    includes: &[
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/math.wgsl"),
        include_pair!("shaders/pbr/brdf.wgsl"),
        include_pair!("shaders/fullscreen.wgsl"),
    ],
    define_sets: &[
        &[],
        &["HAS_IBL"],
        &["HAS_SHADOWS"],
        &["HAS_IBL", "HAS_SHADOWS"],
    ],
};

/// Stylized (toon) forward shader, compiled by `StylizedPipelineRes::new`.
pub const STYLIZED_FORWARD: ShaderVariantSet = ShaderVariantSet {
    name: "stylized_forward",
    root_path: "shaders/stylized/forward.wgsl",
    root_source: embedded!("shaders/stylized/forward.wgsl"),
    includes: &[
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
    ],
    define_sets: &[&[], &["LOD_CROSSFADE"]],
};

/// Forward+ light-clustering compute shader (`forward_plus.rs`).
pub const FORWARD_PLUS_CLUSTER: ShaderVariantSet = ShaderVariantSet {
    name: "forward_plus_cluster",
    root_path: "shaders/light/forward_plus_cluster.wgsl",
    root_source: embedded!("shaders/light/forward_plus_cluster.wgsl"),
    includes: &[
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Scene-color copy/downsample compute shader (`scene_color.rs`).
pub const SCENE_COLOR: ShaderVariantSet = ShaderVariantSet {
    name: "scene_color",
    root_path: "shaders/pbr/scene_color.wgsl",
    root_source: embedded!("shaders/pbr/scene_color.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Skybox background shader (`skybox_feature.rs`).
pub const SKYBOX: ShaderVariantSet = ShaderVariantSet {
    name: "skybox",
    root_path: "shaders/skybox/skybox.wgsl",
    root_source: embedded!("shaders/skybox/skybox.wgsl"),
    includes: &[include_pair!("shaders/common/uniforms.wgsl")],
    define_sets: &[&[]],
};

/// Depth-only shadow shader for the 2D-atlas tiling route
/// (`shadow_feature/pipeline.rs`).
pub const SHADOW_DEPTH: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth",
    root_path: "shaders/light/shadow_depth.wgsl",
    root_source: embedded!("shaders/light/shadow_depth.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Multiview cascade shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_multiview",
    root_path: "shaders/light/shadow_depth_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_multiview.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Multiview point-cube shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_CUBE_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_cube_multiview",
    root_path: "shaders/light/shadow_depth_cube_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_cube_multiview.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Multiview spot shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_SPOT_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_spot_multiview",
    root_path: "shaders/light/shadow_depth_spot_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_spot_multiview.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Screen-space decal projection shader (`decal_feature.rs`).
pub const DECAL: ShaderVariantSet = ShaderVariantSet {
    name: "decal",
    root_path: "shaders/decal/decal.wgsl",
    root_source: embedded!("shaders/decal/decal.wgsl"),
    includes: &[include_pair!("shaders/common/uniforms.wgsl")],
    define_sets: &[&[]],
};

/// HDR -> LDR tonemap fullscreen shader. The source is a Rust string literal
/// in `unlit/fullscreen.rs` (no on-disk WGSL file); the root path is a
/// synthetic diagnostic identifier.
pub const FULLSCREEN_TONEMAP: ShaderVariantSet = ShaderVariantSet {
    name: "fullscreen_tonemap",
    root_path: "generated/tonemap_fullscreen.wgsl",
    root_source: crate::unlit::TONEMAP_SHADER_SRC,
    includes: &[],
    define_sets: &[&[]],
};

/// LDR composite blit shader (`unlit/fullscreen.rs`).
pub const POST_COMPOSITE: ShaderVariantSet = ShaderVariantSet {
    name: "post_composite",
    root_path: "shaders/post/composite.wgsl",
    root_source: embedded!("shaders/post/composite.wgsl"),
    includes: &[],
    define_sets: &[&[]],
};

/// Fullscreen shaders initialized by both the 2D-only and 3D render paths.
pub const SHARED_VARIANT_SETS: &[ShaderVariantSet] = &[];

/// Material shaders initialized only when the 3D render package is present.
pub const RENDER3D_VARIANT_SETS: &[ShaderVariantSet] = &[
    FULLSCREEN_TONEMAP,
    POST_COMPOSITE,
    LIT_FORWARD,
    UNLIT_FORWARD,
    PBR_GBUFFER,
    PBR_DEFERRED_LIGHTING,
    STYLIZED_FORWARD,
    FORWARD_PLUS_CLUSTER,
    SCENE_COLOR,
    SKYBOX,
    SHADOW_DEPTH,
    SHADOW_DEPTH_MULTIVIEW,
    SHADOW_DEPTH_CUBE_MULTIVIEW,
    SHADOW_DEPTH_SPOT_MULTIVIEW,
    DECAL,
];

/// Every shader variant set this crate can ask the GPU to compile.
pub const SHADER_VARIANT_SETS: &[ShaderVariantSet] = &[
    LIT_FORWARD,
    UNLIT_FORWARD,
    PBR_GBUFFER,
    PBR_DEFERRED_LIGHTING,
    STYLIZED_FORWARD,
    FORWARD_PLUS_CLUSTER,
    SCENE_COLOR,
    SKYBOX,
    SHADOW_DEPTH,
    SHADOW_DEPTH_MULTIVIEW,
    SHADOW_DEPTH_CUBE_MULTIVIEW,
    SHADOW_DEPTH_SPOT_MULTIVIEW,
    DECAL,
    FULLSCREEN_TONEMAP,
    POST_COMPOSITE,
];

/// Compose one variant of `set`: resolve its registered `#import` closure and
/// apply `defines`. This is the single runtime composition path — every
/// `*_shader_source*` helper in this crate delegates here, so the WGSL the
/// pipelines compile is byte-identical to what
/// [`acacia_shader::validate_variant_set`] validates for the same entry.
pub(crate) fn compose(set: &ShaderVariantSet, defines: &BTreeSet<String>) -> String {
    let mut provider = InMemorySourceProvider::new();
    for (path, source) in set.includes {
        provider.insert(*path, *source);
    }
    preprocess(set.root_path, set.root_source, defines, &provider)
        .unwrap_or_else(|e| panic!("{}: shader preprocessing failed: {e}", set.name))
        .wgsl
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_shader::validate_variant_set;

    fn defines(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| (*s).to_string()).collect()
    }

    fn define_sets_of(set: &ShaderVariantSet) -> Vec<BTreeSet<&str>> {
        set.define_sets
            .iter()
            .map(|d| d.iter().copied().collect())
            .collect()
    }

    /// Every registered variant of every set composes and fully
    /// naga-validates through the shared AOT harness.
    #[test]
    fn every_registered_variant_validates() {
        for set in SHADER_VARIANT_SETS {
            let variants = validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                variants.len(),
                set.define_sets.len(),
                "{}: one composed variant per registered define set",
                set.name
            );
        }
    }

    /// Set names and root paths must be unique, and define sets unique
    /// within each set (a duplicate would stage the same variant twice).
    #[test]
    fn registry_entries_are_unique() {
        let mut names = std::collections::BTreeSet::new();
        let mut roots = std::collections::BTreeSet::new();
        for set in SHADER_VARIANT_SETS {
            assert!(names.insert(set.name), "duplicate set name {}", set.name);
            assert!(
                roots.insert(set.root_path),
                "duplicate root path {}",
                set.root_path
            );
            let unique: std::collections::BTreeSet<_> = define_sets_of(set).into_iter().collect();
            assert_eq!(
                unique.len(),
                set.define_sets.len(),
                "{}: duplicate define set",
                set.name
            );
        }
    }

    /// The public runtime composition helpers must produce byte-identical
    /// WGSL to the registry entry they are declared to delegate to.
    #[test]
    fn runtime_helpers_compose_from_the_registry() {
        use crate::lit::LitMaterial;
        use crate::pbr::PbrMaterial;
        use crate::stylized::StylizedMaterial;
        use crate::unlit::UnlitMaterial;

        let crossfade = defines(&["LOD_CROSSFADE"]);
        assert_eq!(
            LitMaterial::shader_source_with_defines(&crossfade),
            compose(&LIT_FORWARD, &crossfade)
        );
        let gpu_driven = defines(&["GPU_DRIVEN_INSTANCING"]);
        assert_eq!(
            UnlitMaterial::shader_source_with_defines(&gpu_driven),
            compose(&UNLIT_FORWARD, &gpu_driven)
        );
        assert_eq!(
            PbrMaterial::gbuffer_shader_source_with_defines(&crossfade),
            compose(&PBR_GBUFFER, &crossfade)
        );
        assert_eq!(
            PbrMaterial::lighting_shader_source_with_defines(&defines(&["HAS_IBL"])),
            compose(&PBR_DEFERRED_LIGHTING, &defines(&["HAS_IBL"]))
        );
        assert_eq!(
            StylizedMaterial::shader_source_with_defines(&crossfade),
            compose(&STYLIZED_FORWARD, &crossfade)
        );
    }

    /// The registered define sets mirror the pipeline constructors' requests
    /// (the call sites listed in the module docs). A new define at a call
    /// site must be registered here — and vice versa.
    #[test]
    fn registered_define_sets_mirror_pipeline_call_sites() {
        fn as_sets<'a>(sets: &[&'a [&'a str]]) -> Vec<BTreeSet<&'a str>> {
            sets.iter().map(|d| d.iter().copied().collect()).collect()
        }

        // lit/pipeline.rs `LitPipelineRes::new`
        assert_eq!(
            define_sets_of(&LIT_FORWARD),
            as_sets(&[
                &[],
                &["FORWARD_PLUS"],
                &["LOD_CROSSFADE"],
                &["FORWARD_PLUS", "LOD_CROSSFADE"],
                &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
            ])
        );
        // unlit/pipeline.rs `UnlitPipelineRes::new`
        assert_eq!(
            define_sets_of(&UNLIT_FORWARD),
            as_sets(&[
                &[],
                &["GPU_DRIVEN_INSTANCING"],
                &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
            ])
        );
        // pbr/pipeline.rs `PbrPipelineRes::new`
        assert_eq!(
            define_sets_of(&PBR_GBUFFER),
            as_sets(&[&[], &["LOD_CROSSFADE"]])
        );
        // pbr/deferred.rs `DeferredLightingPipelineRes::new`
        assert_eq!(
            define_sets_of(&PBR_DEFERRED_LIGHTING),
            as_sets(&[
                &[],
                &["HAS_IBL"],
                &["HAS_SHADOWS"],
                &["HAS_IBL", "HAS_SHADOWS"]
            ])
        );
        // stylized/pipeline.rs `StylizedPipelineRes::new`
        assert_eq!(
            define_sets_of(&STYLIZED_FORWARD),
            as_sets(&[&[], &["LOD_CROSSFADE"]])
        );
        // Every other module is compiled exactly once, with no defines.
        for set in SHADER_VARIANT_SETS {
            if matches!(
                set.name,
                "lit_forward"
                    | "unlit_forward"
                    | "pbr_gbuffer"
                    | "pbr_deferred_lighting"
                    | "stylized_forward"
            ) {
                continue;
            }
            assert_eq!(
                define_sets_of(set),
                as_sets(&[&[]]),
                "{}: static modules register exactly the empty define set",
                set.name
            );
        }
    }
}
