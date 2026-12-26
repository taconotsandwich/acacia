//! Static shader variant registry for acacia-render.
//!
//! Declares every authored WGSL module together with the define sets its
//! runtime package lookups can request, so the whole variant space is
//! statically enumerable for AOT composition, validation, and backend compilation via
//! [`acacia_shader::validate_variant_set`].
//!
//! Feed sites covered:
//! * `immediate/gpu.rs` — the debug immediate-mode module.
//! * `immediate/outline.rs` — the editor's selection outline.
//! * `depth_resolve.rs` — the resolve of a multisampled depth attachment.
//! * `depth_resolve/packed.rs` — the resolve of a multisampled integer G-buffer
//!   carrier.
//! * `keyed_sort.rs` — the shared GPU bitonic sort.
//!
//! `camera_source.rs` and `compile.rs` contain no shader feeds: the former is
//! the camera/compositor source-provider contract, the latter is render-graph
//! (pass/resource) compilation. acacia-render has no runtime-provided shader
//! sources; every module it compiles is embedded below. The IBL kernels left
//! with the 3D lighting domain (acacia-light3d) and the GPU cull kernel with
//! the 3D render domain (acacia-render3d); each crate declares the WGSL it
//! actually feeds.
//!
//! Sources are the minified `OUT_DIR` copies used by the AOT compiler, and
//! canonical paths follow the workspace `shaders/` layout used by the shader
//! preprocessor.

use acacia_shader::ShaderVariantSet;

const GIZMO_LINE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/debug/gizmo_line.wgsl"));
const GIZMO_MARKER: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/debug/gizmo_marker.wgsl"));
const GIZMO_SOLID: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/debug/gizmo_solid.wgsl"));

pub const GIZMO_LINE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "gizmo_line",
    root_path: "shaders/debug/gizmo_line.wgsl",
    root_source: GIZMO_LINE,
    includes: &[],
    define_sets: &[&[]],
};

pub const GIZMO_MARKER_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "gizmo_marker",
    root_path: "shaders/debug/gizmo_marker.wgsl",
    root_source: GIZMO_MARKER,
    includes: &[],
    define_sets: &[&[]],
};

pub const GIZMO_SOLID_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "gizmo_solid",
    root_path: "shaders/debug/gizmo_solid.wgsl",
    root_source: GIZMO_SOLID,
    includes: &[],
    define_sets: &[&[]],
};

pub const SELECTION_OUTLINE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "selection_outline",
    root_path: "shaders/render/selection_outline.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/render/selection_outline.wgsl")),
    includes: &[],
    define_sets: &[&[]],
};

const DEPTH_RESOLVE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/render/depth_resolve.wgsl"));
const FILTER_COMMON: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/render/filter_common.wgsl"));
const SEPARABLE_BLUR: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/render/separable_blur.wgsl"));
const COLOR_MATRIX: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/render/color_matrix.wgsl"));
const SHADOW: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/render/shadow.wgsl"));

const FILTER_INCLUDES: &[(&str, &str)] = &[("shaders/render/filter_common.wgsl", FILTER_COMMON)];

const COLOR_MATRIX_INCLUDES: &[(&str, &str)] = &[
    ("shaders/render/filter_common.wgsl", FILTER_COMMON),
    (
        "shaders/common/color.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl")),
    ),
    (
        "shaders/common/upscale.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/upscale.wgsl")),
    ),
];

pub const SEPARABLE_BLUR_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::filters::SEPARABLE_BLUR_SHADER,
    root_path: "shaders/render/separable_blur.wgsl",
    root_source: SEPARABLE_BLUR,
    includes: FILTER_INCLUDES,
    define_sets: &[&[]],
};

pub const COLOR_MATRIX_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::filters::COLOR_MATRIX_SHADER,
    root_path: "shaders/render/color_matrix.wgsl",
    root_source: COLOR_MATRIX,
    includes: COLOR_MATRIX_INCLUDES,
    define_sets: &[&[]],
};

pub const SHADOW_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::filters::SHADOW_SHADER,
    root_path: "shaders/render/shadow.wgsl",
    root_source: SHADOW,
    includes: FILTER_INCLUDES,
    define_sets: &[&[]],
};

pub const DEPTH_RESOLVE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::depth_resolve::DEPTH_RESOLVE_SHADER,
    root_path: "shaders/render/depth_resolve.wgsl",
    root_source: DEPTH_RESOLVE,
    includes: &[
        (
            "shaders/common/fullscreen.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/fullscreen.wgsl")),
        ),
        (
            "shaders/common/gbuffer_header.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_header.wgsl")),
        ),
    ],
    define_sets: &[
        &[],
        &[crate::depth_resolve::MOTION_DEFINE],
        &[crate::depth_resolve::NEAREST_ALPHA_DEFINE],
    ],
};

pub const PACKED_COLOR_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "packed_color_resolve",
    root_path: "shaders/render/packed_color_resolve.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/render/packed_color_resolve.wgsl")),
    includes: &[(
        "shaders/common/gbuffer_codec.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_codec.wgsl")),
    )],
    define_sets: &[&["ALBEDO"], &["NORMAL"], &["METALLIC_ROUGHNESS"], &["NORMAL_FLOAT"]],
};

pub const KEYED_SORT_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::keyed_sort::KEYED_SORT_SHADER,
    root_path: "shaders/render/keyed_sort.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/render/keyed_sort.wgsl")),
    includes: &[],
    define_sets: &[&[]],
};

pub const WORLD_TEXT_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: crate::world_text::WORLD_TEXT_SHADER,
    root_path: "shaders/render/world_text.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/render/world_text.wgsl")),
    includes: &[(
        "shaders/common/color.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl")),
    )],
    define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
};

/// Shader surface installed by the shared render package in both 2D and 3D
/// players. Every render graph resolves the multisampled depth its passes
/// sample, supplies SDF gizmo rendering and the selection outline in both 2D
/// and 3D views, and provides the keyed sort every renderer that orders its
/// draws on the device runs.
pub const SHARED_VARIANT_SETS: &[ShaderVariantSet] = &[
    GIZMO_LINE_VARIANTS,
    GIZMO_MARKER_VARIANTS,
    GIZMO_SOLID_VARIANTS,
    SELECTION_OUTLINE_VARIANTS,
    DEPTH_RESOLVE_VARIANTS,
    PACKED_COLOR_VARIANTS,
    KEYED_SORT_VARIANTS,
    SEPARABLE_BLUR_VARIANTS,
    COLOR_MATRIX_VARIANTS,
    SHADOW_VARIANTS,
    WORLD_TEXT_VARIANTS,
];

/// Every shader variant set acacia-render can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    GIZMO_LINE_VARIANTS,
    GIZMO_MARKER_VARIANTS,
    GIZMO_SOLID_VARIANTS,
    SELECTION_OUTLINE_VARIANTS,
    DEPTH_RESOLVE_VARIANTS,
    PACKED_COLOR_VARIANTS,
    KEYED_SORT_VARIANTS,
    SEPARABLE_BLUR_VARIANTS,
    COLOR_MATRIX_VARIANTS,
    SHADOW_VARIANTS,
    WORLD_TEXT_VARIANTS,
];
