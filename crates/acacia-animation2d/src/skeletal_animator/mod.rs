//! 2D skeletal [`Animator2D`] component, `.node` descriptor field adapters,
//! `Frame`/`Fixed` simulation schedules, `PlaybackTable` lifecycle,
//! `AnimationTagEvent` dispatch, and `CHECKPOINT_DOMAIN_2D` capture/restore.

pub mod checkpoints;
pub mod component;
mod graph_montage;
mod overrides;
#[cfg(feature = "native-scripts")]
mod script_world;
pub mod systems;

pub use checkpoints::{AnimatorSnapshot2D, CHECKPOINT_DOMAIN_2D, capture_2d};
pub use component::{Animator2D, Animator2DError};
pub use systems::{ANIM_EVALUATE_2D_SET, animator_2d_evaluate_system};

#[cfg(test)]
#[path = "../tests/skeletal_animator/mod.rs"]
mod tests;
