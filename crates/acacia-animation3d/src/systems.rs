pub(crate) mod cadence;
pub(crate) mod clip_evictions;
#[cfg(any(test, feature = "runtime-render"))]
pub(crate) mod controller_outputs;
pub mod evaluation;
pub(crate) mod evaluation_cache;
mod evaluation_samples;
pub(crate) mod frame_demand;
mod lod;
#[cfg(feature = "physics")]
pub(crate) mod physics_coupling;
mod presentation;
#[cfg(feature = "runtime-render")]
pub mod render_sync;
pub(crate) mod root_motion;
pub(crate) mod simulation;
pub(crate) mod socket_attachments;

#[path = "systems/rollback.rs"]
mod rollback;
pub use rollback::AnimationSnapshot;
#[path = "systems/checkpoints.rs"]
pub(crate) mod checkpoints;
pub use checkpoints::{AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints};
#[cfg(feature = "runtime-render")]
#[path = "systems/view_lod.rs"]
mod view_lod;
#[cfg(feature = "runtime-render")]
pub use view_lod::{AnimationViewLodVotes, select_animation_view_lod};
#[cfg(feature = "physics")]
#[path = "systems/ragdoll_control.rs"]
mod ragdoll_control;
#[cfg(feature = "physics")]
pub use ragdoll_control::animation_prepare_ragdolls;

#[cfg(any(test, feature = "benchmarks"))]
pub mod benchmarks;

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/systems/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/timing/mod.rs"]
mod timing_tests;

#[cfg(test)]
#[path = "tests/lod/runtime.rs"]
mod lod_tests;
