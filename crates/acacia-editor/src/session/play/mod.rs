use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_node::NodeData;

use crate::play::{PlayModeBackend, PlayRunMode, PlaySessionState, PlayUiCanvasSnapshot, PlayViewport};

mod commands;
mod domain;
mod error;
mod frames;
mod game_window;
mod hierarchy;
mod input;
mod inspection;
mod live_edits;
mod running_node;
mod world;

pub use error::{FrameSlotExportError, PlayKeyError, SessionPlayError};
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
    pub ui_canvases: Arc<Vec<PlayUiCanvasSnapshot>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayStatus {
    pub state: PlaySessionState,
    pub backend_active: bool,
    pub scripts_loaded: bool,
    /// The frame the game last reported it reached: 0 from when it enters
    /// until it first advances, and 0 while no session runs.
    pub frame: u64,
}

#[derive(Debug, Default)]
pub(super) struct PlayDomain {
    session_state: PlaySessionState,
    backend: Option<Box<dyn PlayModeBackend + Send>>,
    /// The mode last sent to a backend that runs the game on a loop of its
    /// own, or `None` while the session is advanced by stepping it.
    own_loop: Option<PlayRunMode>,
    viewport: PlayViewport,
    /// Whether the session holds `viewport` already, so an unchanged one is
    /// not sent again.
    viewport_sent: bool,
    key_labels: Option<Vec<(String, String)>>,
    key_labels_sent: bool,
    /// The editor's copy of the running world.
    world: world::PlayWorld,
    input: input::PlayInputView,
    /// The frame the game last reported it reached.
    frame: u64,
    /// What the game last asked its window for.
    game_window: game_window::GameWindow,
    /// The rings the backend presents its frames into, or `None` while it
    /// presents none and the Game View shows nothing of Play.
    frames: Option<frames::PlayFrames>,
    /// Whether the rings made for the session keep their frames on the GPU.
    sharing: frames::FrameSharing,
    console_error_pause_enabled: bool,
    console_collapse_enabled: bool,
    console_clear_on_play: bool,
    /// Imported assets the game failed to decode, taken after each step and
    /// held until the host hands them to its import service.
    failed_loads: Vec<crate::play::PlayFailedLoad>,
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
