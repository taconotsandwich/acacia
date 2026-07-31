//! Post-processing effects: depth copy, HiZ pyramid, SSAO, SSR, volumetrics,
//! bloom, color grading, anti-aliasing, tone mapping, and swapchain composite.

pub mod anti_aliasing;
pub mod bloom;
pub mod color_grading;
pub mod composite;
pub mod depth_copy;
pub mod fullscreen;
pub mod hiz;
pub mod pipeline_cache;
mod shader_package;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod ssao;
pub mod ssao_config;
pub mod ssao_temporal;
pub mod ssr;
pub mod ssr_config;
pub mod ssr_temporal;
pub mod tonemap;
pub mod volumetric;
pub mod volumetric_config;

pub use anti_aliasing::{AntiAliasingConfig, AntiAliasingFeature, AntiAliasingMode};
pub use bloom::{BloomConfig, BloomFeature};
pub use color_grading::{ColorGradingConfig, ColorGradingFeature, ColorGradingMode};
pub use composite::CompositeFeature;
pub use depth_copy::DepthCopyFeature;
pub use fullscreen::FullscreenPipelineRes;
pub use hiz::{HiZBuildFeature, HiZConfig};
pub use ssao::SsaoFeature;
pub use ssao_config::SsaoConfig;
pub use ssao_temporal::{
    reproject_to_prev_uv, unproject_to_world, Reprojection, SsaoTemporalState,
};
pub use ssr::SsrFeature;
pub use ssr_config::SsrConfig;
pub use ssr_temporal::SsrTemporalState;
pub use tonemap::{TonemapConfig, TonemapFeature};
pub use volumetric::VolumetricFeature;
pub use volumetric_config::VolumetricConfig;
