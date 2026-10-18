use std::collections::BTreeMap;

use crate::play::{
    PlayModeBackend, PlayRunMode, PlaySessionState, PlayUiCanvasSnapshot, PlayViewport,
};

mod commands;
mod domain;
mod frames;

#[derive(Clone)]
pub struct PlayFrame {
    pub live: acacia_node::NodeFile,
    pub ui_canvases: Vec<PlayUiCanvasSnapshot>,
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
    /// The frame the game last reported it reached.
    frame: u64,
    /// The rings a backend that draws its own frames presents into, or
    /// `None` while the editor draws the game itself.
    frames: Option<frames::PlayFrames>,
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
