//! Offline lighting bake: a portable CPU path tracer that projects the light
//! reaching probe positions onto L1 spherical harmonics.
//!
//! The baker owns its scene ([`BakeScene`]: triangles with Lambertian
//! materials, analytic lights and a uniform environment) and traces rays in
//! batches through a [`TraceBackend`]. [`CpuBackend`] traces with the crate's
//! own BVH; a GPU or hardware ray-tracing backend implements the same trait.
//!
//! A bake is deterministic for a fixed seed: every path draws from its own
//! random stream and every probe is projected on its own, so the result does
//! not depend on how many threads trace it.
//!
//! Probes gather indirect light only. Lights are not geometry, so a probe ray
//! never sees an emitter the renderer already shades directly: analytic
//! lights reach a probe only after reflecting off a surface, while emissive
//! surfaces and the environment are seen directly.

mod backend;
mod bvh;
mod integrator;
mod light;
mod rng;
mod sampling;
mod scene;
mod sh;

pub use backend::{CpuBackend, Hit, Ray, TraceBackend};
pub use integrator::{bake_probes, BakeSettings};
pub use light::BakeLight;
pub use scene::{BakeMaterial, BakeScene, BakeSceneError, MaterialId};
pub use sh::ShL1;
