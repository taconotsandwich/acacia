//! The animation tasks through the behavior runtime: graphs of task nodes,
//! bound against the types `BehaviorAnimationPlugin` registers, run on a
//! scene whose animators run the animation runtime's systems.

#![cfg(any(feature = "animation2d", feature = "animation3d"))]

#[path = "../../src/tests/assets.rs"]
mod assets;
mod binding;
#[cfg(all(feature = "graph-authoring", feature = "animation2d", feature = "animation3d"))]
mod catalog;
#[path = "../../src/tests/fixture.rs"]
mod fixture;
#[cfg(feature = "animation3d")]
mod parameter;
#[cfg(feature = "animation2d")]
mod playback;
#[cfg(feature = "animation3d")]
mod pose;
#[cfg(feature = "animation3d")]
#[path = "../../src/tests/pose_scene.rs"]
mod pose_scene;
#[cfg(feature = "animation2d")]
mod rust_brain;
#[cfg(feature = "animation2d")]
mod skeletal2d;
#[cfg(feature = "animation2d")]
mod sprite;
#[cfg(feature = "animation2d")]
#[path = "../../src/tests/sprite_clip.rs"]
mod sprite_clip;
#[cfg(feature = "animation2d")]
#[path = "../../src/tests/sprite_scene.rs"]
mod sprite_scene;
#[path = "../../src/tests/tasks.rs"]
mod tasks;

use acacia_behavior_animation::BehaviorAnimationPlugin;
