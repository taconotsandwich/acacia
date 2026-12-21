//! Water surfaces: the wave spectrum and the surface it raises.
//!
//! The waves gameplay depends on are evaluated on the CPU from a seeded
//! spectrum, so a height query gives the same answer with or without a GPU
//! and at any render quality. The GPU adds only the shorter waves that are
//! drawn but never queried. The component that authors a surface and the
//! world's queryable surfaces sit behind the `runtime` feature; their
//! scripting API lives in acacia-water-ffi.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
pub mod buoyancy;
pub mod cascade;
#[cfg(feature = "runtime")]
pub mod engine;
mod fft;
pub mod field;
#[cfg(feature = "physics-3d")]
pub mod float;
#[cfg(feature = "runtime-render")]
mod gpu;
#[cfg(feature = "runtime")]
pub mod node_descriptor;
#[cfg(feature = "runtime")]
pub mod plugin;
#[cfg(feature = "runtime")]
mod query;
mod random;
pub mod sample;
#[cfg(any(feature = "shader-authoring", all(test, feature = "runtime-render")))]
pub mod shader_registry;
pub mod spectrum;
#[cfg(feature = "runtime")]
pub mod surface;
#[cfg(feature = "runtime")]
pub mod surfaces;

#[cfg(feature = "runtime")]
pub use buoyancy::{Buoyancy, FloatingBody, InvalidBuoyancy, MAX_BUOYANCY_RESOLUTION, WaterPush};
pub use cascade::{OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT, WaveCascade};
pub use field::{CPU_RESOLUTION, WaveField, WaveFrame};
#[cfg(feature = "physics-3d")]
pub use float::{BUOYANCY_SET, float_bodies};
#[cfg(feature = "runtime")]
pub use node_descriptor::{register_buoyancy_descriptor, register_water_surface_descriptor};
#[cfg(feature = "runtime")]
pub use plugin::WaterPlugin;
#[cfg(feature = "runtime")]
pub use query::Water;
pub use sample::{SurfaceWaves, WaterSample};
pub use spectrum::{GRAVITY, WaveSpectrum, deep_water_frequency};
#[cfg(feature = "runtime")]
pub use surface::{InvalidWaterSurface, WaterKind, WaterSurface};
#[cfg(feature = "runtime")]
pub use surfaces::{WATER_SURFACES_SET, WaterSurfaces, update_water_surfaces};

pub mod script;

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/gpu_cascades.rs"]
mod gpu_cascades;
