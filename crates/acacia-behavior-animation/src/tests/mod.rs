//! What the animation tasks keep under a brain's playback keys, and the ids
//! they register, which only the crate itself can read. What the public API
//! shows of the tasks is tested in `tests/integration`, on the same scene.

mod assets;
mod fixture;
mod ids;
mod key;
#[cfg(feature = "animation2d")]
mod playback;
#[cfg(feature = "animation3d")]
mod pose;
#[cfg(feature = "animation3d")]
mod pose_scene;
#[cfg(feature = "animation2d")]
mod sprite;
#[cfg(feature = "animation2d")]
mod sprite_clip;
#[cfg(feature = "animation2d")]
mod sprite_scene;
mod tasks;

use crate::BehaviorAnimationPlugin;
