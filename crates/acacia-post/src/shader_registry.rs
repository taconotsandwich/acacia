//! Static shader variant registry for acacia-post.
//!
//! Declares every WGSL module this crate feeds to `wgpu` together with the
//! define sets its call sites can request, so the whole variant space is
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`].
//!
//! Four composition mechanisms exist in this crate and each is captured:
//!
//! * **Plain static modules** — fed verbatim (`anti_aliasing.rs`,
//!   `color_grading.rs`, `depth_copy.rs`, `exposure/gpu.rs`, `hiz.rs`, the
//!   composite blit of `fullscreen.rs`, the blur/copy kernels of
//!   `ssao.rs`/`ssao/resources.rs`, `ssr.rs`/`ssr/resources.rs`/
//!   `ssr/build.rs`, and the volumetric cluster-params prepass).
//! * **`#import`/`#ifdef` roots** — `volumetric/resources.rs` inlines
//!   `constants.wgsl`/`froxel.wgsl` into the scatter and integrate kernels and
//!   the apply draw, and resolves the `CLUSTERED_LIGHTS` guard; declared with
//!   includes plus both define sets. Every kernel that maps between screen UV
//!   and NDC (SSAO, SSR, both temporal resolves and, through `froxel.wgsl`,
//!   the volumetric kernels and the apply draw) imports `screen_uv.wgsl`.
//!   The temporal anti-aliasing resolve imports `motion.wgsl`, and through it
//!   the public camera block.
//! * **Precision preludes (Rust-side string substitution)** — the SSAO, SSR,
//!   and bloom HDR kernels are single-sourced over the `hf` half-type alias
//!   and prefixed at pipeline-build time with `precision::F16_PRELUDE` or
//!   `precision::F32_PRELUDE` (`with_precision_prelude`, selected by
//!   `GpuDevice::supports_f16`). That selection is not a preprocessor define,
//!   so each produced form is registered as its own static entry; the prelude
//!   text is repeated here as a literal (`concat!` cannot reference consts)
//!   and `tests/integration/shader_registry.rs` pins each entry byte-for-byte to
//!   `with_precision_prelude`'s output.
//! * **Rust-generated source** — the tonemap fullscreen shader has no on-disk
//!   `.wgsl` asset; `fullscreen.rs` builds it as a string literal and the
//!   registry entry carries a synthetic `generated/` root path.
//!
//! Sources are otherwise the minified `OUT_DIR` copies — byte-identical to
//! what the feed sites hand to `wgpu` — and canonical paths follow the
//! workspace `shaders/` layout used by the shader preprocessor.

use acacia_shader::ShaderVariantSet;

const ANTI_ALIASING: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/anti_aliasing.wgsl"));
const COLOR_GRADING: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/color_grading.wgsl"));
const DEPTH_COPY: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/depth_copy.wgsl"));
const DEPTH_OF_FIELD: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/depth_of_field.wgsl"
));
const EXPOSURE_HISTOGRAM: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/exposure_histogram.wgsl"
));
const HIZ_BUILD: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/hiz_build.wgsl"));
const SSAO_BLUR: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao_blur.wgsl"));
const SSAO_TEMPORAL: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao_temporal.wgsl"));
const SSAO_HISTORY_COPY: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/ssao_history_copy.wgsl"
));
const SSR_HISTORY_COPY: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/ssr_history_copy.wgsl"
));
const SSR_TEMPORAL: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr_temporal.wgsl"));
const VOLUMETRIC_CLUSTER_PARAMS: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/volumetric_cluster_params.wgsl"
));
const VOLUMETRIC_SCATTER: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/volumetric_scatter.wgsl"
));
const VOLUMETRIC_INTEGRATE: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/volumetric_integrate.wgsl"
));
const ATMOSPHERE_APPLY: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/post/atmosphere_apply.wgsl"
));
const MOTION_BLUR: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/motion_blur.wgsl"));
const TEMPORAL_AA: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/temporal_aa.wgsl"));
const COMMON_MOTION: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/motion.wgsl"));
const PUBLIC_RENDER_CAMERA: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/public/render/camera.wgsl"
));
const COMPOSITE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/composite.wgsl"));
const COMMON_CONSTANTS: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl"));
const COMMON_FROXEL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl"));
const COMMON_SCREEN_UV: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/common/screen_uv.wgsl"));

// The two precision preludes, literal copies of `precision::F16_PRELUDE` /
// `precision::F32_PRELUDE` (pinned by test). One entry per produced form of
// each `hf`-parametrised kernel.
const BLOOM_F16: &str = concat!(
    "enable f16;\nalias hf = f16;\nalias hf2 = vec2<f16>;\nalias hf3 = vec3<f16>;\nalias hf4 = vec4<f16>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/bloom.wgsl"))
);
const BLOOM_F32: &str = concat!(
    "alias hf = f32;\nalias hf2 = vec2<f32>;\nalias hf3 = vec3<f32>;\nalias hf4 = vec4<f32>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/bloom.wgsl"))
);
const SSAO_F16: &str = concat!(
    "enable f16;\nalias hf = f16;\nalias hf2 = vec2<f16>;\nalias hf3 = vec3<f16>;\nalias hf4 = vec4<f16>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao.wgsl"))
);
const SSAO_F32: &str = concat!(
    "alias hf = f32;\nalias hf2 = vec2<f32>;\nalias hf3 = vec3<f32>;\nalias hf4 = vec4<f32>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao.wgsl"))
);
const SSR_F16: &str = concat!(
    "enable f16;\nalias hf = f16;\nalias hf2 = vec2<f16>;\nalias hf3 = vec3<f16>;\nalias hf4 = vec4<f16>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr.wgsl"))
);
const SSR_F32: &str = concat!(
    "alias hf = f32;\nalias hf2 = vec2<f32>;\nalias hf3 = vec3<f32>;\nalias hf4 = vec4<f32>;\n",
    include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr.wgsl"))
);

const ANTI_ALIASING_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "anti_aliasing",
    root_path: "shaders/post/anti_aliasing.wgsl",
    root_source: ANTI_ALIASING,
    includes: &[],
    define_sets: &[&[]],
};
const COLOR_GRADING_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "color_grading",
    root_path: "shaders/post/color_grading.wgsl",
    root_source: COLOR_GRADING,
    includes: &[],
    define_sets: &[&[]],
};
const FULLSCREEN_TONEMAP_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "fullscreen_tonemap",
    root_path: "generated/tonemap_fullscreen.wgsl",
    root_source: crate::fullscreen::TONEMAP_SHADER_SRC,
    includes: &[],
    define_sets: &[&[]],
};
const POST_COMPOSITE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "post_composite",
    root_path: "shaders/post/composite.wgsl",
    root_source: COMPOSITE,
    includes: &[],
    define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
};
const BLOOM_F16_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "bloom_f16",
    root_path: "shaders/post/bloom.wgsl",
    root_source: BLOOM_F16,
    includes: &[],
    define_sets: &[&[]],
};
const BLOOM_F32_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "bloom_f32",
    root_path: "shaders/post/bloom.wgsl",
    root_source: BLOOM_F32,
    includes: &[],
    define_sets: &[&[]],
};
const DEPTH_COPY_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "depth_copy",
    root_path: "shaders/post/depth_copy.wgsl",
    root_source: DEPTH_COPY,
    includes: &[],
    define_sets: &[&[]],
};
const DEPTH_OF_FIELD_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "depth_of_field",
    root_path: "shaders/post/depth_of_field.wgsl",
    root_source: DEPTH_OF_FIELD,
    includes: &[],
    define_sets: &[&[]],
};
const EXPOSURE_HISTOGRAM_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "exposure_histogram",
    root_path: "shaders/post/exposure_histogram.wgsl",
    root_source: EXPOSURE_HISTOGRAM,
    includes: &[],
    define_sets: &[&[]],
};
const HIZ_BUILD_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "hiz_build",
    root_path: "shaders/post/hiz_build.wgsl",
    root_source: HIZ_BUILD,
    includes: &[],
    define_sets: &[&[]],
};
const SSAO_BLUR_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssao_blur",
    root_path: "shaders/post/ssao_blur.wgsl",
    root_source: SSAO_BLUR,
    includes: &[],
    define_sets: &[&[]],
};
const SSAO_TEMPORAL_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssao_temporal",
    root_path: "shaders/post/ssao_temporal.wgsl",
    root_source: SSAO_TEMPORAL,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};
const SSAO_HISTORY_COPY_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssao_history_copy",
    root_path: "shaders/post/ssao_history_copy.wgsl",
    root_source: SSAO_HISTORY_COPY,
    includes: &[],
    define_sets: &[&[]],
};
const SSR_HISTORY_COPY_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssr_history_copy",
    root_path: "shaders/post/ssr_history_copy.wgsl",
    root_source: SSR_HISTORY_COPY,
    includes: &[],
    define_sets: &[&[]],
};
const SSR_TEMPORAL_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssr_temporal",
    root_path: "shaders/post/ssr_temporal.wgsl",
    root_source: SSR_TEMPORAL,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};
const VOLUMETRIC_CLUSTER_PARAMS_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "volumetric_cluster_params",
    root_path: "shaders/post/volumetric_cluster_params.wgsl",
    root_source: VOLUMETRIC_CLUSTER_PARAMS,
    includes: &[],
    define_sets: &[&[]],
};
const VOLUMETRIC_SCATTER_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "volumetric_scatter",
    root_path: "shaders/post/volumetric_scatter.wgsl",
    root_source: VOLUMETRIC_SCATTER,
    includes: &[
        (
            "shaders/common/sh_l2.wgsl",
            include_str!("../../../shaders/common/sh_l2.wgsl"),
        ),
        (
            "shaders/public/render/environment.wgsl",
            include_str!("../../../shaders/public/render/environment.wgsl"),
        ),
        (
            "shaders/light/data.wgsl",
            include_str!("../../../shaders/light/data.wgsl"),
        ),
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        ("shaders/common/froxel.wgsl", COMMON_FROXEL),
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
    ],
    define_sets: &[&[], &["CLUSTERED_LIGHTS"]],
};
const VOLUMETRIC_INTEGRATE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "volumetric_integrate",
    root_path: "shaders/post/volumetric_integrate.wgsl",
    root_source: VOLUMETRIC_INTEGRATE,
    includes: &[
        ("shaders/common/froxel.wgsl", COMMON_FROXEL),
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
    ],
    define_sets: &[&[]],
};
const ATMOSPHERE_APPLY_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "atmosphere_apply",
    root_path: "shaders/post/atmosphere_apply.wgsl",
    root_source: ATMOSPHERE_APPLY,
    includes: &[
        (
            "shaders/fullscreen.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
        ),
        (
            "shaders/public/render/camera.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/public/render/camera.wgsl"
            )),
        ),
        (
            "shaders/common/aerial.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/aerial.wgsl")),
        ),
        (
            "shaders/common/froxel.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl")),
        ),
        (
            "shaders/common/screen_uv.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/screen_uv.wgsl")),
        ),
    ],
    define_sets: &[&["ATMOSPHERE"], &["FOG"], &["ATMOSPHERE", "FOG"]],
};
const MOTION_BLUR_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "motion_blur",
    root_path: "shaders/post/motion_blur.wgsl",
    root_source: MOTION_BLUR,
    includes: &[
        ("shaders/common/motion.wgsl", COMMON_MOTION),
        ("shaders/public/render/camera.wgsl", PUBLIC_RENDER_CAMERA),
    ],
    define_sets: &[&[]],
};

const TEMPORAL_AA_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "temporal_aa",
    root_path: "shaders/post/temporal_aa.wgsl",
    root_source: TEMPORAL_AA,
    includes: &[
        ("shaders/common/motion.wgsl", COMMON_MOTION),
        ("shaders/public/render/camera.wgsl", PUBLIC_RENDER_CAMERA),
    ],
    define_sets: &[&[]],
};
const SSAO_F16_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssao_f16",
    root_path: "shaders/post/ssao.wgsl",
    root_source: SSAO_F16,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};
const SSAO_F32_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssao_f32",
    root_path: "shaders/post/ssao.wgsl",
    root_source: SSAO_F32,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};
const SSR_F16_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssr_f16",
    root_path: "shaders/post/ssr.wgsl",
    root_source: SSR_F16,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};
const SSR_F32_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ssr_f32",
    root_path: "shaders/post/ssr.wgsl",
    root_source: SSR_F32,
    includes: &[
        ("shaders/common/screen_uv.wgsl", COMMON_SCREEN_UV),
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        (
            "shaders/common/gbuffer_codec.wgsl",
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/common/gbuffer_codec.wgsl"
            )),
        ),
    ],
    define_sets: &[&[]],
};

/// The shared post effects' shader surface: bloom, color grading,
/// anti-aliasing, tone mapping and composite. Dimension-neutral, so a 2D-only
/// player that carries the `acacia-post` package bakes exactly these.
pub const SHARED_VARIANT_SETS: &[ShaderVariantSet] = &[
    ANTI_ALIASING_VARIANTS,
    COLOR_GRADING_VARIANTS,
    FULLSCREEN_TONEMAP_VARIANTS,
    POST_COMPOSITE_VARIANTS,
    BLOOM_F16_VARIANTS,
    BLOOM_F32_VARIANTS,
];

/// The depth-consuming passes' shader surface, reachable only from a 3D render
/// path: depth copy, HiZ, SSAO, SSR, volumetrics, depth of field, the
/// exposure meter and the temporal resolve.
pub const POST3D_VARIANT_SETS: &[ShaderVariantSet] = &[
    DEPTH_COPY_VARIANTS,
    DEPTH_OF_FIELD_VARIANTS,
    EXPOSURE_HISTOGRAM_VARIANTS,
    HIZ_BUILD_VARIANTS,
    SSAO_BLUR_VARIANTS,
    SSAO_TEMPORAL_VARIANTS,
    SSAO_HISTORY_COPY_VARIANTS,
    SSR_HISTORY_COPY_VARIANTS,
    SSR_TEMPORAL_VARIANTS,
    VOLUMETRIC_CLUSTER_PARAMS_VARIANTS,
    VOLUMETRIC_SCATTER_VARIANTS,
    VOLUMETRIC_INTEGRATE_VARIANTS,
    ATMOSPHERE_APPLY_VARIANTS,
    MOTION_BLUR_VARIANTS,
    TEMPORAL_AA_VARIANTS,
    SSAO_F16_VARIANTS,
    SSAO_F32_VARIANTS,
    SSR_F16_VARIANTS,
    SSR_F32_VARIANTS,
];

/// Every shader variant set acacia-post can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ANTI_ALIASING_VARIANTS,
    COLOR_GRADING_VARIANTS,
    FULLSCREEN_TONEMAP_VARIANTS,
    POST_COMPOSITE_VARIANTS,
    DEPTH_COPY_VARIANTS,
    DEPTH_OF_FIELD_VARIANTS,
    EXPOSURE_HISTOGRAM_VARIANTS,
    HIZ_BUILD_VARIANTS,
    SSAO_BLUR_VARIANTS,
    SSAO_TEMPORAL_VARIANTS,
    SSAO_HISTORY_COPY_VARIANTS,
    SSR_HISTORY_COPY_VARIANTS,
    SSR_TEMPORAL_VARIANTS,
    VOLUMETRIC_CLUSTER_PARAMS_VARIANTS,
    VOLUMETRIC_SCATTER_VARIANTS,
    VOLUMETRIC_INTEGRATE_VARIANTS,
    ATMOSPHERE_APPLY_VARIANTS,
    MOTION_BLUR_VARIANTS,
    TEMPORAL_AA_VARIANTS,
    BLOOM_F16_VARIANTS,
    BLOOM_F32_VARIANTS,
    SSAO_F16_VARIANTS,
    SSAO_F32_VARIANTS,
    SSR_F16_VARIANTS,
    SSR_F32_VARIANTS,
];
