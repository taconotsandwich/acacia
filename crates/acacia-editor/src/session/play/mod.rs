use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_node::{NodeData, NodeFile};
use acacia_project::play_plan::InstanceView;

use crate::play::{PlayLaunchValue, PlayLog, PlaySessionState, PlayUICanvasSnapshot, PlayViewport};

mod commands;
mod domain;
mod error;
mod frames;
mod game_window;
mod hierarchy;
mod input;
mod inspection;
mod instance;
mod instances;
mod live_edits;
mod running_node;
mod world;

pub use error::{FrameSlotExportError, PlayInstanceError, PlayKeyError, SessionPlayError};
pub use frames::FrameSlotExporter;
pub use input::PlayKeyCheck;

/// The running world as the editor last heard of it, for a surface that
/// draws it.
#[derive(Clone, Debug)]
pub struct PlayFrame {
    /// Rises with every change to the world the editor holds, so a surface
    /// that drew this generation has nothing new to draw.
    pub generation: u64,
    pub live: Arc<Vec<NodeData>>,
    pub ui_canvases: Arc<Vec<PlayUICanvasSnapshot>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayStatus {
    pub state: PlaySessionState,
    pub backend_active: bool,
    pub scripts_loaded: bool,
    /// The frame the focused game last reported it reached: 0 from when it
    /// enters until it first advances, and 0 while no session runs.
    pub frame: u64,
}

/// One game of Play.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlayInstanceStatus {
    pub name: String,
    /// The state of this game. One that ended keeps its last until Play ends.
    pub state: PlaySessionState,
    /// The frame the game last reported it reached.
    pub frame: u64,
}

/// One game for Play to start.
#[derive(Debug)]
struct GameStart {
    /// What tells the game from the others of Play.
    name: String,
    /// Whether Play ends when this game does.
    essential: bool,
    world: NodeFile,
    launch_values: Vec<PlayLaunchValue>,
    /// Whether the game has a window. A headless one hears nothing of the Game
    /// View and shows no frames.
    view: InstanceView,
}

/// What one game said, with the name of the game.
#[derive(Debug)]
struct InstanceLog {
    instance: String,
    log: PlayLog,
}

/// What the Game View gives every game of Play.
#[derive(Debug, Default)]
struct GameViewSetup {
    viewport: PlayViewport,
    key_labels: Option<Vec<(String, String)>>,
    /// Makes the textures a session's rings keep their frames in.
    frame_exporter: Option<Arc<dyn FrameSlotExporter>>,
}

#[derive(Debug)]
pub(super) struct PlayDomain {
    /// The state of Play as a whole.
    session_state: PlaySessionState,
    /// The games of Play in the order they start, and outside Play the first
    /// one's alone. It is never empty.
    instances: Vec<instance::PlayInstance>,
    /// The index of the game the Game View and the panels show.
    focused: usize,
    game_view: GameViewSetup,
    /// What the games said, until the Console is told of it.
    logs: Vec<InstanceLog>,
    console_error_pause_enabled: bool,
    console_collapse_enabled: bool,
    console_clear_on_play: bool,
}

pub fn overlay_live_transforms(authored: &mut acacia_node::NodeFile, live: &acacia_node::NodeFile) {
    let by_id: BTreeMap<_, _> = live.nodes.iter().map(|node| (node.id, node)).collect();
    for node in &mut authored.nodes {
        let Some(live_node) = by_id.get(&node.id) else {
            continue;
        };
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_3d.as_mut(), live_node.transform_3d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_2d.as_mut(), live_node.transform_2d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/session/play_instances.rs"]
mod tests;
