//! The engine's animation tasks for behavior graphs: native tasks that play,
//! stop, wait on and observe sprite and pose animation, and that set pose
//! parameters, each through its animation crate's `engine` functions and
//! public component methods.

#[cfg(all(feature = "graph-authoring", any(feature = "animation2d", feature = "animation3d")))]
mod catalog;
#[cfg(feature = "animation3d")]
mod parameter;
#[cfg(any(feature = "animation2d", feature = "animation3d"))]
mod playback;
#[cfg(feature = "animation3d")]
mod pose;
#[cfg(feature = "animation2d")]
mod sprite;

use acacia_app::{App, Plugin};
use acacia_behavior::engine::{NativeTaskSet, NativeTaskType};

/// Every animation task type this build has: the shared playback tasks with
/// either animation package, and each package's own tasks with it. With
/// `graph-authoring`, each carries the listing the editor's palette shows.
pub fn task_types() -> Vec<NativeTaskType> {
    let types = std::iter::empty::<NativeTaskType>();
    #[cfg(any(feature = "animation2d", feature = "animation3d"))]
    let types = types.chain(playback::task_types());
    #[cfg(feature = "animation2d")]
    let types = types.chain(sprite::task_types());
    #[cfg(feature = "animation3d")]
    let types = types.chain(pose::task_types()).chain(parameter::task_types());
    #[cfg(all(feature = "graph-authoring", any(feature = "animation2d", feature = "animation3d")))]
    let types = types.map(catalog::listed);
    types.collect()
}

/// Registers [`task_types`] into the world's `NativeTaskSet`, so behavior
/// graphs bind their animation task nodes to them. `BehaviorPlugin` inserts
/// that set, so this plugin is added after it.
pub struct BehaviorAnimationPlugin;

impl Plugin for BehaviorAnimationPlugin {
    fn build(&self, app: &mut App) {
        let Some(set) = app.world.get_resource_mut::<NativeTaskSet>() else {
            tracing::error!("BehaviorAnimationPlugin was added before BehaviorPlugin; no animation task is registered");
            return;
        };
        for task_type in task_types() {
            let id = task_type.id().to_string();
            if let Err(error) = set.register(task_type) {
                tracing::error!(task = %id, %error, "an animation task type did not register");
            }
        }
    }
}

#[cfg(all(test, any(feature = "animation2d", feature = "animation3d")))]
mod tests;
