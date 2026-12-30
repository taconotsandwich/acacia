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
//! `Mixed` analytic lights (`BakeScene::lights`) reach probes and lightmaps
//! only after reflecting off a surface, so the renderer's direct lighting is
//! never counted twice. `Baked` analytic lights (`BakeScene::baked_lights`)
//! project direct light onto probes and lightmaps as well as bounce light,
//! since the renderer skips them; `Realtime` lights are ignored by the bake.
//! Emissive surfaces and the environment are seen directly.
//!
//! With the `scene` feature, `bake_scene_lighting` bakes the probe volumes and
//! lightmap targets of a saved scene, and `SceneBake::write` publishes each
//! beside it as `<scene>.lighting-probes-<node>.acaciadata` or
//! `<scene>.lighting-lightmap-<node>.acaciadata`.

#![forbid(unsafe_code)]

mod backend;
mod bvh;
mod control;
mod integrator;
mod light;
mod rng;
mod sampling;
mod scene;
#[cfg(feature = "scene")]
mod scene_bake;
mod sh;

pub use backend::{CpuBackend, Hit, TraceBackend, TraceRay};
pub use control::{BakeCancelled, BakeControl, BakeProgress};
pub use integrator::{BakeSettings, bake_probes};
pub use light::BakeLight;
pub use scene::{BakeMaterial, BakeScene, BakeSceneError, MaterialId};
#[cfg(feature = "scene")]
pub use scene_bake::{
    BakedLightmap, BakedProbeVolume, LightingBakeProfileError, LightmapDensity, SceneBake, SceneBakeError,
    bake_scene_lighting, lightmap_density, parse_lighting_bake_profile,
};
pub use sh::ShL1;
