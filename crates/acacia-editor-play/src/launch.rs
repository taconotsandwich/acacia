use std::fmt;
use std::path::Path;

use acacia_asset::RuntimeRole;
use acacia_node::{NodeFile, NodeLoadPolicy, UnloadedComponent};
use acacia_project::play_plan::InstanceView;
use serde::{Deserialize, Serialize};

/// Everything a game is started with.
#[derive(Clone, Copy, Debug)]
pub struct PlaySessionStart<'a> {
    pub world: &'a NodeFile,
    /// Which of the project's programs plays the game: its client's, or its
    /// dedicated server's.
    pub role: RuntimeRole,
    /// Where the game's assets and scripts are resolved.
    pub project_root: &'a Path,
    /// The launch values this game is given. Each wins over the value of the
    /// same key in the environment and in the project's `[launch]` defaults.
    pub launch_values: &'a [PlayLaunchValue],
    /// The components the game does not load, which its program may not know:
    /// what a build of its role leaves out, and what no build of the project
    /// may have.
    pub unloaded_components: &'a [UnloadedComponent],
    /// Whether the game shows its frames. A headless one hears nothing of what
    /// the host set for the Game View.
    pub view: InstanceView,
}

impl<'a> PlaySessionStart<'a> {
    /// A client with a window that is given no launch value of its own and
    /// leaves no component out.
    pub fn new(world: &'a NodeFile, project_root: &'a Path) -> Self {
        Self {
            world,
            role: RuntimeRole::Client,
            project_root,
            launch_values: &[],
            unloaded_components: &[],
            view: InstanceView::Window,
        }
    }

    /// What the game does not load of its world and of any node asset.
    pub fn load_policy(&self) -> NodeLoadPolicy {
        let components = self.unloaded_components.iter().cloned();
        match self.role {
            RuntimeRole::Client => NodeLoadPolicy::for_client(components),
            RuntimeRole::Server => NodeLoadPolicy::for_server(components),
        }
    }
}

/// A launch value on its way into a game, or one the game published on its way
/// out.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayLaunchValue {
    /// The key as text, which the game checks when it takes the value.
    pub key: String,
    pub value: String,
}

impl PlayLaunchValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Names the key alone: the value can be a secret, and what is formatted for a
/// failure message ends up in a log.
impl fmt::Debug for PlayLaunchValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlayLaunchValue")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
