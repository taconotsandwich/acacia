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
//! - `lit/pipeline.rs` (`LitPipelineRes::new`): baseline, `LOD_CROSSFADE`,
//!   and the slice-5 `GPU_DRIVEN_INSTANCING`+`BINDLESS` pipeline.
//! - `unlit/pipeline.rs` (`UnlitPipelineRes::new`): baseline,
//!   `GPU_DRIVEN_INSTANCING`, `GPU_DRIVEN_INSTANCING`+`BINDLESS`.
//! - `pbr/pipeline.rs` (`PbrPipelineRes::new`): baseline, `LOD_CROSSFADE`,
//!   `HAS_SHADOWS`, `ALPHA_TO_COVERAGE`, and the lighting tiers with
//!   `HAS_SSR`, `HAS_COOKIES`, and `HAS_COOKIES`+`HAS_SSR`.
//! - `pbr/deferred.rs` (`DeferredLightingPipelineRes::new`): baseline,
//!   `HAS_SHADOWS`, `HAS_SSS_SPLIT`, and the lighting tiers with
//!   `HAS_SSR`, `HAS_COOKIES`, and `HAS_COOKIES`+`HAS_SSR`.
//! - `stylized/pipeline.rs` (`StylizedPipelineRes::new`): baseline,
//!   `LOD_CROSSFADE`.
//! - Everything else is a static single-variant module (`includes: &[]`
//!   only where the root has no `#import`s, `define_sets: &[&[]]`).

use std::collections::BTreeSet;

use acacia_shader::{InMemorySourceProvider, ShaderVariantSet, preprocess};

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
        include_pair!("shaders/common/material.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/vertex_media.wgsl"),
        include_pair!("shaders/common/aerial.wgsl"),
        include_pair!("shaders/common/froxel.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
        include_pair!("shaders/light/clusters.wgsl"),
        include_pair!("shaders/light/cluster_types.wgsl"),
        include_pair!("shaders/light/reflection_types.wgsl"),
        include_pair!("shaders/pbr/shading/sky.wgsl"),
        include_pair!("shaders/common/sh_l2.wgsl"),
    ],
    define_sets: &[&[], &["LOD_CROSSFADE"], &["GPU_DRIVEN_INSTANCING", "BINDLESS"]],
};

/// Forward unlit shader (`UnlitMaterial`), compiled by `UnlitPipelineRes::new`.
pub const UNLIT_FORWARD: ShaderVariantSet = ShaderVariantSet {
    name: "unlit_forward",
    root_path: "shaders/unlit/unlit.wgsl",
    root_source: embedded!("shaders/unlit/unlit.wgsl"),
    includes: &[
        include_pair!("shaders/common/material.wgsl"),
        include_pair!("shaders/unlit/unlit_material.wgsl"),
        include_pair!("shaders/unlit/passes.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/vertex_media.wgsl"),
        include_pair!("shaders/common/aerial.wgsl"),
        include_pair!("shaders/common/froxel.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[&[], &["GPU_DRIVEN_INSTANCING"], &["GPU_DRIVEN_INSTANCING", "BINDLESS"]],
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
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/vertex_media.wgsl"),
        include_pair!("shaders/common/aerial.wgsl"),
        include_pair!("shaders/common/froxel.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
        include_pair!("shaders/pbr/brdf.wgsl"),
        include_pair!("shaders/common/material.wgsl"),
        include_pair!("shaders/common/gbuffer_output.wgsl"),
        include_pair!("shaders/pbr/gbuffer_material.wgsl"),
        include_pair!("shaders/pbr/passes.wgsl"),
        include_pair!("shaders/pbr/gbuffer_encode.wgsl"),
        include_pair!("shaders/common/gbuffer_codec.wgsl"),
        include_pair!("shaders/light/shadow_types.wgsl"),
        include_pair!("shaders/pbr/lighting_shadows.wgsl"),
        include_pair!("shaders/common/gbuffer_header.wgsl"),
        include_pair!("shaders/pbr/shading/surface.wgsl"),
        include_pair!("shaders/pbr/diffusion_profile.wgsl"),
        include_pair!("shaders/pbr/shading/hair.wgsl"),
        include_pair!("shaders/pbr/shading/shadows.wgsl"),
        include_pair!("shaders/pbr/shading/direct.wgsl"),
        include_pair!("shaders/pbr/shading/punctual.wgsl"),
        include_pair!("shaders/pbr/shading/area.wgsl"),
        include_pair!("shaders/pbr/shading/lookup.wgsl"),
        include_pair!("shaders/pbr/shading/cloud_shadow.wgsl"),
        include_pair!("shaders/pbr/shading/cookies.wgsl"),
        include_pair!("shaders/light/cloud_shadow_types.wgsl"),
        include_pair!("shaders/pbr/shading/indirect.wgsl"),
        include_pair!("shaders/pbr/shading/reflections.wgsl"),
        include_pair!("shaders/pbr/shading/probes.wgsl"),
        include_pair!("shaders/pbr/shading/lightmaps.wgsl"),
        include_pair!("shaders/pbr/shading/sky.wgsl"),
        include_pair!("shaders/common/sh_l2.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
        include_pair!("shaders/light/clusters.wgsl"),
        include_pair!("shaders/light/cluster_types.wgsl"),
        include_pair!("shaders/light/reflection_types.wgsl"),
    ],
    define_sets: &[
        &[],
        &["LOD_CROSSFADE"],
        &["HAS_SHADOWS"],
        &["HAS_SHADOWS", "LOD_CROSSFADE"],
        &["ALPHA_TO_COVERAGE"],
        &["ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
        &["ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
        &["ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_SSR"],
        &["HAS_SSR", "LOD_CROSSFADE"],
        &["HAS_SSR", "HAS_SHADOWS"],
        &["HAS_SSR", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_SSR", "ALPHA_TO_COVERAGE"],
        &["HAS_SSR", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
        &["HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
        &["HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_COOKIES"],
        &["HAS_COOKIES", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "HAS_SHADOWS"],
        &["HAS_COOKIES", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "ALPHA_TO_COVERAGE"],
        &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
        &["HAS_COOKIES", "ALPHA_TO_COVERAGE", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "HAS_SSR"],
        &["HAS_COOKIES", "HAS_SSR", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS"],
        &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE"],
        &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE", "LOD_CROSSFADE"],
        &["HAS_COOKIES", "HAS_SSR", "ALPHA_TO_COVERAGE", "HAS_SHADOWS"],
        &[
            "HAS_COOKIES",
            "HAS_SSR",
            "ALPHA_TO_COVERAGE",
            "HAS_SHADOWS",
            "LOD_CROSSFADE",
        ],
    ],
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
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
        include_pair!("shaders/light/clusters.wgsl"),
        include_pair!("shaders/light/cluster_types.wgsl"),
        include_pair!("shaders/light/reflection_types.wgsl"),
        include_pair!("shaders/pbr/brdf.wgsl"),
        include_pair!("shaders/pbr/gbuffer_encode.wgsl"),
        include_pair!("shaders/common/gbuffer_codec.wgsl"),
        include_pair!("shaders/light/shadow_types.wgsl"),
        include_pair!("shaders/pbr/lighting_shadows.wgsl"),
        include_pair!("shaders/common/gbuffer_header.wgsl"),
        include_pair!("shaders/pbr/shading/surface.wgsl"),
        include_pair!("shaders/pbr/diffusion_profile.wgsl"),
        include_pair!("shaders/pbr/shading/hair.wgsl"),
        include_pair!("shaders/pbr/shading/shadows.wgsl"),
        include_pair!("shaders/pbr/shading/direct.wgsl"),
        include_pair!("shaders/pbr/shading/punctual.wgsl"),
        include_pair!("shaders/pbr/shading/area.wgsl"),
        include_pair!("shaders/pbr/shading/lookup.wgsl"),
        include_pair!("shaders/pbr/shading/cloud_shadow.wgsl"),
        include_pair!("shaders/pbr/shading/cookies.wgsl"),
        include_pair!("shaders/light/cloud_shadow_types.wgsl"),
        include_pair!("shaders/pbr/shading/indirect.wgsl"),
        include_pair!("shaders/pbr/shading/reflections.wgsl"),
        include_pair!("shaders/pbr/shading/probes.wgsl"),
        include_pair!("shaders/pbr/shading/lightmaps.wgsl"),
        include_pair!("shaders/pbr/shading/sky.wgsl"),
        include_pair!("shaders/common/sh_l2.wgsl"),
        include_pair!("shaders/common/fullscreen.wgsl"),
        include_pair!("shaders/fullscreen.wgsl"),
    ],
    define_sets: &[
        &[],
        &["HAS_SHADOWS"],
        &["HAS_SSS_SPLIT"],
        &["HAS_SHADOWS", "HAS_SSS_SPLIT"],
        &["HAS_SSR"],
        &["HAS_SSR", "HAS_SHADOWS"],
        &["HAS_SSR", "HAS_SSS_SPLIT"],
        &["HAS_SSR", "HAS_SHADOWS", "HAS_SSS_SPLIT"],
        &["HAS_COOKIES"],
        &["HAS_COOKIES", "HAS_SHADOWS"],
        &["HAS_COOKIES", "HAS_SSS_SPLIT"],
        &["HAS_COOKIES", "HAS_SHADOWS", "HAS_SSS_SPLIT"],
        &["HAS_COOKIES", "HAS_SSR"],
        &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS"],
        &["HAS_COOKIES", "HAS_SSR", "HAS_SSS_SPLIT"],
        &["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS", "HAS_SSS_SPLIT"],
    ],
};

/// The single-pass subsurface gather/composite, with per-sample sharp colour.
pub const SUBSURFACE: ShaderVariantSet = ShaderVariantSet {
    name: "subsurface",
    root_path: "shaders/pbr/subsurface.wgsl",
    root_source: embedded!("shaders/pbr/subsurface.wgsl"),
    includes: &[
        include_pair!("shaders/pbr/diffusion_profile.wgsl"),
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/gbuffer_header.wgsl"),
        include_pair!("shaders/common/gbuffer_codec.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/fullscreen.wgsl"),
        include_pair!("shaders/fullscreen.wgsl"),
    ],
    define_sets: &[&[], &["MULTISAMPLED"]],
};

/// Stylized (toon) forward shader, compiled by `StylizedPipelineRes::new`.
pub const STYLIZED_FORWARD: ShaderVariantSet = ShaderVariantSet {
    name: "stylized_forward",
    root_path: "shaders/stylized/forward.wgsl",
    root_source: embedded!("shaders/stylized/forward.wgsl"),
    includes: &[
        include_pair!("shaders/common/material.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/vertex.wgsl"),
        include_pair!("shaders/common/vertex_media.wgsl"),
        include_pair!("shaders/common/aerial.wgsl"),
        include_pair!("shaders/common/froxel.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/noise.wgsl"),
        include_pair!("shaders/common/lod_dither.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
    ],
    define_sets: &[&[], &["LOD_CROSSFADE"]],
};

/// The light clustering compute shader (`light_clusters.rs`).
pub const LIGHT_CLUSTERS: ShaderVariantSet = ShaderVariantSet {
    name: "light_clusters",
    root_path: "shaders/light/build_clusters.wgsl",
    root_source: embedded!("shaders/light/build_clusters.wgsl"),
    includes: &[
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/math.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
        include_pair!("shaders/light/cluster_types.wgsl"),
        include_pair!("shaders/light/reflection_types.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Per-light screen-space contact mask.
pub const CONTACT_SHADOWS: ShaderVariantSet = ShaderVariantSet {
    name: "contact_shadows",
    root_path: "shaders/light/contact_shadows.wgsl",
    root_source: embedded!("shaders/light/contact_shadows.wgsl"),
    includes: &[
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/common/gbuffer_codec.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/light/types.wgsl"),
        include_pair!("shaders/light/data.wgsl"),
        include_pair!("shaders/public/render/environment.wgsl"),
    ],
    define_sets: &[&[]],
};

pub const REFLECTION_ARRAY_COPY: ShaderVariantSet = ShaderVariantSet {
    name: "reflection_array_copy",
    root_path: "shaders/light/reflection_array_copy.wgsl",
    root_source: embedded!("shaders/light/reflection_array_copy.wgsl"),
    includes: &[],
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

/// Skybox background shader (`sky_feature.rs`).
pub const SKYBOX: ShaderVariantSet = ShaderVariantSet {
    name: "skybox",
    root_path: "shaders/skybox/skybox.wgsl",
    root_source: embedded!("shaders/skybox/skybox.wgsl"),
    includes: &[
        include_pair!("shaders/common/constants.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/sky/rotation.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/view_ray.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Depth-only shadow shader for the 2D-atlas tiling route
/// (`shadow_feature/pipeline.rs`).
pub const SHADOW_DEPTH: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth",
    root_path: "shaders/light/shadow_depth.wgsl",
    root_source: embedded!("shaders/light/shadow_depth.wgsl"),
    includes: &[
        include_pair!("shaders/light/shadow_depth_common.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Multiview cascade shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_multiview",
    root_path: "shaders/light/shadow_depth_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_multiview.wgsl"),
    includes: &[
        include_pair!("shaders/light/shadow_depth_common.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Multiview point-cube shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_CUBE_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_cube_multiview",
    root_path: "shaders/light/shadow_depth_cube_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_cube_multiview.wgsl"),
    includes: &[
        include_pair!("shaders/light/shadow_depth_common.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Multiview spot shadow shader (built only on `supports_multiview()`).
pub const SHADOW_DEPTH_SPOT_MULTIVIEW: ShaderVariantSet = ShaderVariantSet {
    name: "shadow_depth_spot_multiview",
    root_path: "shaders/light/shadow_depth_spot_multiview.wgsl",
    root_source: embedded!("shaders/light/shadow_depth_spot_multiview.wgsl"),
    includes: &[
        include_pair!("shaders/light/shadow_depth_common.wgsl"),
        include_pair!("shaders/common/instance.wgsl"),
    ],
    define_sets: &[&[]],
};

/// Screen-space decal projection shader (`decal_feature.rs`).
pub const DECAL: ShaderVariantSet = ShaderVariantSet {
    name: "decal",
    root_path: "shaders/decal/decal.wgsl",
    root_source: embedded!("shaders/decal/decal.wgsl"),
    includes: &[
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
    ],
    define_sets: &[&[]],
};

pub const DECAL_CODEC: ShaderVariantSet = ShaderVariantSet {
    name: "decal_codec",
    root_path: "shaders/decal/codec.wgsl",
    root_source: embedded!("shaders/decal/codec.wgsl"),
    includes: &[include_pair!("shaders/common/gbuffer_codec.wgsl")],
    define_sets: &[&[], &["DECODE"], &["MULTISAMPLED"], &["DECODE", "MULTISAMPLED"]],
};

/// The object motion pass (`object_motion.rs`).
pub const OBJECT_MOTION: ShaderVariantSet = ShaderVariantSet {
    name: "object_motion",
    root_path: "shaders/motion/object_motion.wgsl",
    root_source: embedded!("shaders/motion/object_motion.wgsl"),
    includes: &[
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/uniforms.wgsl"),
        include_pair!("shaders/public/render/camera.wgsl"),
        include_pair!("shaders/common/motion.wgsl"),
        include_pair!("shaders/common/screen_uv.wgsl"),
    ],
    define_sets: &[&[], &["RIGID_INSTANCING"]],
};

pub const TRANSPARENT_CULL_SORT: ShaderVariantSet = ShaderVariantSet {
    name: "transparent_cull_sort",
    root_path: "shaders/cull/transparent_cull_sort.wgsl",
    root_source: embedded!("shaders/cull/transparent_cull_sort.wgsl"),
    includes: &[
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/render/sort_key.wgsl"),
    ],
    define_sets: &[&[], &["COMPACT_READ"]],
};

/// Fullscreen shaders initialized by both the 2D-only and 3D render paths.
pub const SHARED_VARIANT_SETS: &[ShaderVariantSet] = &[];

pub const OPAQUE_COMPACT: ShaderVariantSet = ShaderVariantSet {
    name: "opaque_compact",
    root_path: "shaders/cull/opaque_compact.wgsl",
    root_source: embedded!("shaders/cull/opaque_compact.wgsl"),
    includes: &[
        include_pair!("shaders/common/instance.wgsl"),
        include_pair!("shaders/common/hiz.wgsl"),
        include_pair!("shaders/cull/hiz_test.wgsl"),
    ],
    define_sets: &[&[], &["HIZ_OCCLUSION", "HIZ_PHASE1"], &["HIZ_OCCLUSION", "HIZ_PHASE2"]],
};

/// Material shaders initialized only when the 3D render package is present.
pub const RENDER3D_VARIANT_SETS: &[ShaderVariantSet] = &[
    OPAQUE_COMPACT,
    LIT_FORWARD,
    UNLIT_FORWARD,
    PBR_GBUFFER,
    PBR_DEFERRED_LIGHTING,
    SUBSURFACE,
    STYLIZED_FORWARD,
    LIGHT_CLUSTERS,
    CONTACT_SHADOWS,
    REFLECTION_ARRAY_COPY,
    SCENE_COLOR,
    SKYBOX,
    SHADOW_DEPTH,
    SHADOW_DEPTH_MULTIVIEW,
    SHADOW_DEPTH_CUBE_MULTIVIEW,
    SHADOW_DEPTH_SPOT_MULTIVIEW,
    DECAL,
    DECAL_CODEC,
    OBJECT_MOTION,
    TRANSPARENT_CULL_SORT,
];

/// Every shader variant set this crate can ask the GPU to compile.
pub const SHADER_VARIANT_SETS: &[ShaderVariantSet] = &[
    OPAQUE_COMPACT,
    LIT_FORWARD,
    UNLIT_FORWARD,
    PBR_GBUFFER,
    PBR_DEFERRED_LIGHTING,
    SUBSURFACE,
    STYLIZED_FORWARD,
    LIGHT_CLUSTERS,
    CONTACT_SHADOWS,
    REFLECTION_ARRAY_COPY,
    SCENE_COLOR,
    SKYBOX,
    SHADOW_DEPTH,
    SHADOW_DEPTH_MULTIVIEW,
    SHADOW_DEPTH_CUBE_MULTIVIEW,
    SHADOW_DEPTH_SPOT_MULTIVIEW,
    DECAL,
    DECAL_CODEC,
    OBJECT_MOTION,
    TRANSPARENT_CULL_SORT,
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
#[path = "tests/shader_registry/mod.rs"]
mod tests;
