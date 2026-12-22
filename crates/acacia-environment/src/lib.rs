//! The world around a scene: the planet's atmosphere and the sky it draws.
//!
//! The CPU model in [`atmosphere`] is the reference the GPU passes are tested
//! against and the twin gameplay code queries, so it carries no GPU or ECS
//! dependency. The components that author it sit behind the `runtime`
//! feature and what hands them to the renderer behind `runtime-render`; their
//! scripting API lives in acacia-environment-ffi.

#![forbid(unsafe_code)]

pub mod atmosphere;
#[cfg(feature = "runtime")]
mod zone_overrides;
#[cfg(feature = "runtime")]
pub use atmosphere_zone::AtmosphereOverride;
#[cfg(feature = "runtime")]
pub use cloud_zone::VolumetricCloudsOverride;
#[cfg(feature = "runtime")]
#[cfg(feature = "runtime")]
pub mod atmosphere_component;
#[cfg(feature = "runtime-render")]
mod atmosphere_luts;
#[cfg(feature = "runtime")]
mod atmosphere_zone;
#[cfg(feature = "runtime-render")]
mod cloud_noise;

pub mod script;

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/cloud_noise/mod.rs"]
mod cloud_noise_tests;
#[cfg(feature = "runtime-render")]
mod cloud_noise_upload;
#[cfg(feature = "runtime-render")]
mod cloud_render;
#[cfg(feature = "runtime-render")]
mod cloud_shadows;
#[cfg(feature = "runtime")]
mod cloud_zone;
#[cfg(feature = "runtime")]
pub mod clouds;
#[cfg(feature = "runtime")]
pub mod engine;
#[cfg(feature = "runtime")]
pub mod fog;
#[cfg(feature = "runtime")]
pub use fog::{InvalidVolumetricFog, VolumetricFog};
#[cfg(feature = "runtime-render")]
mod environment_capture;
#[cfg(feature = "runtime-render")]
mod fog_render;
#[cfg(feature = "runtime")]
pub mod node_descriptor;
#[cfg(feature = "runtime")]
pub mod plugin;
#[cfg(any(feature = "shader-authoring", all(test, feature = "runtime-render")))]
pub mod shader_registry;
#[cfg(feature = "runtime")]
pub mod sky_cubemap;
#[cfg(feature = "runtime-render")]
pub mod sky_cubemap_render;

pub use atmosphere::{AtmosphereMedium, MediumSample, mie_phase, rayleigh_phase};
#[cfg(feature = "runtime")]
pub use atmosphere_component::{Atmosphere, InvalidAtmosphere};
#[cfg(feature = "runtime")]
pub use clouds::{InvalidVolumetricClouds, VolumetricClouds};
#[cfg(feature = "runtime")]
pub use node_descriptor::{
    register_atmosphere_descriptor, register_clouds_descriptor, register_fog_descriptor,
    register_sky_cubemap_descriptor,
};
#[cfg(feature = "runtime")]
pub use plugin::EnvironmentPlugin;
#[cfg(feature = "runtime")]
pub use sky_cubemap::{InvalidSkyCubemap, SkyCubemap};
#[cfg(feature = "runtime-render")]
pub use sky_cubemap_render::author_sky_cubemap;

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/gpu/mod.rs"]
mod gpu_tests;
