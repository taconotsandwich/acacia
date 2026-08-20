//! FFI exports for the `acacia-vfx` particle emitter components.
//!
//! Mirrors the structure of the other component FFIs: a `#[repr(C)]`
//! [`FfiParticleEmitter`] struct carries each emitter's serializable authored
//! fields (`effect`, `backend`, `seed`, `max_particles`, `auto_play`) across the
//! boundary, with `get`/`set` round-tripping the whole struct and dedicated
//! entry points for the playback state machine (`play`/`pause`/`stop`/`restart`),
//! emission (`emit`), and queries (`is_playing`, `get_particle_count`).
//!
//! The emitter stores its effect as a serializable
//! [`AssetRef<ParticleEffect>`](acacia_core::AssetRef) (an id wrapper), *not* a
//! live `Handle`, so the effect field round-trips as raw UUID bytes — the asset
//! system resolves the id into a handle when simulation needs the effect data.

mod component;
mod playback;
mod queries;

pub use component::FfiParticleEmitter;
#[cfg(feature = "acacia-particles2d")]
pub use component::{acacia_particle_emitter_2d_get, acacia_particle_emitter_2d_set};
#[cfg(feature = "acacia-particles3d")]
pub use component::{acacia_particle_emitter_get, acacia_particle_emitter_set};
#[cfg(feature = "acacia-particles2d")]
pub use playback::{
    acacia_particle_emitter_2d_clear, acacia_particle_emitter_2d_emit,
    acacia_particle_emitter_2d_pause, acacia_particle_emitter_2d_play,
    acacia_particle_emitter_2d_restart, acacia_particle_emitter_2d_stop,
};
#[cfg(feature = "acacia-particles3d")]
pub use playback::{
    acacia_particle_emitter_clear, acacia_particle_emitter_emit, acacia_particle_emitter_pause,
    acacia_particle_emitter_play, acacia_particle_emitter_restart, acacia_particle_emitter_stop,
};
#[cfg(feature = "acacia-particles2d")]
pub use queries::{
    acacia_particle_emitter_2d_get_particle_count, acacia_particle_emitter_2d_is_playing,
};
#[cfg(feature = "acacia-particles3d")]
pub use queries::{acacia_particle_emitter_get_particle_count, acacia_particle_emitter_is_playing};

#[cfg(test)]
#[path = "../tests/ffi/particle_emitter/mod.rs"]
mod tests;
