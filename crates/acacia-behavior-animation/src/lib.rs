//! The engine's animation tasks for behavior graphs: native tasks that play,
//! stop, wait on and observe sprite and pose animation, and that set pose
//! parameters, each through its animation crate's `engine` functions and
//! public component methods.

#![forbid(unsafe_code)]

#[cfg(all(feature = "graph-authoring", any(feature = "animation2d", feature = "animation3d")))]
mod catalog;
#[cfg(feature = "animation3d")]
mod parameter;
#[cfg(feature = "animation2d")]
mod parameter2d;
#[cfg(any(feature = "animation2d", feature = "animation3d"))]
mod playback;
#[cfg(feature = "animation3d")]
mod pose;
#[cfg(feature = "animation2d")]
mod skeletal2d;
#[cfg(feature = "animation2d")]
mod skeletal2d_graph;
#[cfg(feature = "animation2d")]
mod sprite;

use acacia_app::{App, Plugin};
use acacia_behavior::engine::{NativeTaskSet, NativeTaskType};

/// Declares the task types of one of this crate's task modules.
type Declare = fn() -> Vec<NativeTaskType>;

/// The task types this build has, in groups, each with the engine packages
/// that own it. A project has a group when it enables one of them.
const TASK_GROUPS: &[(&[&str], Declare)] = &[
    #[cfg(any(feature = "animation2d", feature = "animation3d"))]
    (&["acacia-animation2d", "acacia-animation3d"], || {
        playback::task_types().into()
    }),
    #[cfg(feature = "animation2d")]
    (&["acacia-animation2d"], || sprite::task_types().into()),
    #[cfg(feature = "animation2d")]
    (&["acacia-animation2d"], || skeletal2d::task_types().into()),
    #[cfg(feature = "animation2d")]
    (&["acacia-animation2d"], || skeletal2d_graph::task_types().into()),
    #[cfg(feature = "animation2d")]
    (&["acacia-animation2d"], || parameter2d::task_types().into()),
    #[cfg(feature = "animation3d")]
    (&["acacia-animation3d"], || pose::task_types().into()),
    #[cfg(feature = "animation3d")]
    (&["acacia-animation3d"], || parameter::task_types().into()),
];

/// The animation task types of a project, by whether it enables an engine
/// package: the shared playback tasks with either animation package, and each
/// package's own tasks with it. With `graph-authoring`, each carries the
/// listing the editor's palette shows.
pub fn task_types(has_package: impl Fn(&str) -> bool) -> Vec<NativeTaskType> {
    let types = TASK_GROUPS
        .iter()
        .filter(|(packages, _)| packages.iter().any(|package| has_package(package)))
        .flat_map(|(_, declare)| declare());
    #[cfg(all(feature = "graph-authoring", any(feature = "animation2d", feature = "animation3d")))]
    let types = types.map(catalog::listed);
    types.collect()
}

/// Registers a project's [`task_types`] into the world's `NativeTaskSet`, so
/// behavior graphs bind their animation task nodes to them. `BehaviorPlugin`
/// inserts that set, so this plugin is added after it.
pub struct BehaviorAnimationPlugin {
    task_types: Vec<NativeTaskType>,
}

impl BehaviorAnimationPlugin {
    /// The plugin of a project, by whether it enables an engine package.
    pub fn new(has_package: impl Fn(&str) -> bool) -> Self {
        Self {
            task_types: task_types(has_package),
        }
    }
}

impl Plugin for BehaviorAnimationPlugin {
    fn build(&self, app: &mut App) {
        let Some(mut set) = app.world.get_resource_mut::<NativeTaskSet>() else {
            tracing::error!("BehaviorAnimationPlugin was added before BehaviorPlugin; no animation task is registered");
            return;
        };
        for task_type in &self.task_types {
            if let Err(error) = set.register(task_type.clone()) {
                tracing::error!(task = %task_type.id(), %error, "an animation task type did not register");
            }
        }
    }
}

#[cfg(all(test, any(feature = "animation2d", feature = "animation3d")))]
mod tests;
