//! Post-processing effects: bloom, color grading, anti-aliasing, tone mapping
//! and swapchain composite are dimension-neutral; depth copy, the HiZ pyramid,
//! SSAO, SSR, volumetrics, depth of field, the exposure meter and temporal
//! anti-aliasing sit behind the `post3d` feature.

#![forbid(unsafe_code)]

pub mod anti_aliasing;
#[cfg(feature = "post3d")]
pub mod atmosphere_apply;
#[cfg(feature = "post3d")]
pub use atmosphere_apply::{AtmosphereApplyPipelines, build_atmosphere_apply};
mod authored_features;
pub mod bloom;
#[cfg(feature = "post3d")]
mod camera_effect_availability;
pub mod color_grading;
pub mod composite;
#[cfg(feature = "post3d")]
pub mod depth_copy;
#[cfg(feature = "post3d")]
pub mod dof;
#[cfg(feature = "post3d")]
pub mod exposure;
pub mod fullscreen;
#[cfg(feature = "post3d")]
pub mod hiz;
#[cfg(feature = "post3d")]
pub mod motion_blur;
pub mod pipeline_cache;
mod shader_package;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
#[cfg(feature = "post3d")]
pub mod ssao;
#[cfg(feature = "post3d")]
pub mod ssao_config;
#[cfg(feature = "post3d")]
pub mod ssao_temporal;
#[cfg(feature = "post3d")]
pub mod ssr;
#[cfg(feature = "post3d")]
pub mod ssr_config;
#[cfg(feature = "post3d")]
pub mod ssr_temporal;
#[cfg(feature = "post3d")]
pub(crate) mod temporal;
#[cfg(feature = "post3d")]
pub mod temporal_aa;
pub mod tonemap;
#[cfg(feature = "post3d")]
pub mod volumetric;
#[cfg(feature = "post3d")]
pub mod volumetric_config;
pub mod zone;

pub use anti_aliasing::{AcaciaAntiAliasingFeature, AntiAliasingConfig, AntiAliasingMode};
pub use authored_features::register_authored_feature_constructors;
pub use bloom::{AcaciaBloomFeature, BloomConfig};
#[cfg(feature = "post3d")]
pub use camera_effect_availability::CameraEffectAvailability;
pub use color_grading::{AcaciaColorGradingFeature, ColorGradingConfig, ColorGradingMode};
pub use composite::AcaciaCompositeFeature;
#[cfg(feature = "post3d")]
pub use depth_copy::AcaciaDepthCopyFeature;
#[cfg(feature = "post3d")]
pub use dof::{AcaciaDepthOfFieldFeature, DepthOfFieldConfig};
#[cfg(feature = "post3d")]
pub use exposure::{
    AcaciaExposureMeterFeature, ExposureMeterPipeline, LuminanceHistogram, LuminanceMeter, adapt_camera_exposure,
    install_exposure_meter, read_back_view_luminance, view_luminance,
};
pub use fullscreen::{FullscreenPipelineRes, install_fullscreen_pipelines};
#[cfg(feature = "post3d")]
pub use hiz::{AcaciaHiZBuildFeature, HiZConfig};
#[cfg(feature = "post3d")]
pub use motion_blur::{AcaciaMotionBlurFeature, MotionBlurConfig};
#[cfg(feature = "post3d")]
pub use ssao::AcaciaSsaoFeature;
#[cfg(feature = "post3d")]
pub use ssao_config::SsaoConfig;
#[cfg(feature = "post3d")]
pub use ssao_temporal::{Reprojection, SsaoTemporalState, reproject_to_prev_uv, unproject_to_world};
#[cfg(feature = "post3d")]
pub use ssr::AcaciaSsrFeature;
#[cfg(feature = "post3d")]
pub use ssr_config::SsrConfig;
#[cfg(feature = "post3d")]
pub use ssr_temporal::SsrTemporalState;
#[cfg(feature = "post3d")]
pub use temporal_aa::{
    AcaciaTemporalAntiAliasingFeature, TEMPORAL_ANTI_ALIASING, TEMPORAL_HDR, TemporalAntiAliasingConfig,
    TemporalAntiAliasingQuality,
};
pub use tonemap::{AcaciaTonemapFeature, TonemapConfig};
#[cfg(feature = "post3d")]
pub use volumetric::AcaciaVolumetricFeature;
#[cfg(feature = "post3d")]
pub use volumetric_config::VolumetricConfig;
pub use zone::{BloomOverride, ColorGradingOverride, TonemapOverride, ZoneOverrides};
#[cfg(feature = "post3d")]
pub use zone::{DepthOfFieldOverride, MotionBlurOverride};

mod uniforms;

pub mod script;

#[cfg(all(test, any(feature = "post3d", feature = "shader-authoring")))]
#[path = "tests/uniform_layout/mod.rs"]
mod uniform_layout;

#[cfg(all(test, feature = "post3d", feature = "shader-authoring"))]
#[path = "tests/gpu/mod.rs"]
mod gpu_tests;
