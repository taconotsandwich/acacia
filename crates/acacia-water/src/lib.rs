//! Water surfaces: the wave spectrum and the surface it raises.
//!
//! The waves gameplay depends on are evaluated on the CPU from a seeded
//! spectrum, so a height query gives the same answer with or without a GPU
//! and at any render quality. The GPU adds only the shorter waves that are
//! drawn but never queried. The component that authors a surface and the
//! world's queryable surfaces sit behind the `runtime` feature, and their
//! scripting API behind `ffi`.

#[cfg(feature = "runtime")]
pub mod buoyancy;
pub mod cascade;
#[cfg(feature = "ffi")]
pub mod ffi;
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
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod spectrum;
#[cfg(feature = "runtime")]
pub mod surface;
#[cfg(feature = "runtime")]
pub mod surfaces;

#[cfg(feature = "runtime")]
pub use buoyancy::{Buoyancy, FloatingBody, InvalidBuoyancy, WaterPush, MAX_BUOYANCY_RESOLUTION};
pub use cascade::{WaveCascade, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT};
pub use field::{WaveField, WaveFrame, CPU_RESOLUTION};
#[cfg(feature = "physics-3d")]
pub use float::{float_bodies, BUOYANCY_SET};
#[cfg(feature = "runtime")]
pub use node_descriptor::{register_buoyancy_descriptor, register_water_surface_descriptor};
#[cfg(feature = "runtime")]
pub use plugin::WaterPlugin;
#[cfg(feature = "runtime")]
pub use query::Water;
pub use sample::{SurfaceWaves, WaterSample};
pub use spectrum::{deep_water_frequency, WaveSpectrum, GRAVITY};
#[cfg(feature = "runtime")]
pub use surface::{InvalidWaterSurface, WaterKind, WaterSurface};
#[cfg(feature = "runtime")]
pub use surfaces::{update_water_surfaces, WaterSurfaces, WATER_SURFACES_SET};

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/gpu_cascades.rs"]
mod gpu_cascades;
