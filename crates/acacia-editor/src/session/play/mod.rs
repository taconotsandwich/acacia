use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_asset::RuntimeRole;
use acacia_node::{NodeData, NodeFile};
use acacia_project::play_plan::{InstanceView, ResolvedInstance};

use crate::play::{PlayLog, PlaySessionState, PlayUICanvasSnapshot, PlayViewport};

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
mod plan_choice;
mod plans;
mod role_content;
mod running_node;
mod waiting;
mod world;

pub use error::{FrameSlotExportError, PlayInstanceError, PlayKeyError, SessionPlanError, SessionPlayError};
pub use frames::FrameSlotExporter;
pub use input::PlayKeyCheck;
pub use plans::{CLIENT_PLAN, PlayPlanCount, PlayPlanOption, PlayPlanSource, PlayPlans};
pub(super) use plans::{ProjectPlanNames, project_plan_names};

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
    pub role: RuntimeRole,
    /// The state of this game. One that waits is starting, and one that ended
    /// keeps its last until Play ends.
    pub state: PlaySessionState,
    /// The frame the game last reported it reached.
    pub frame: u64,
    /// Whether the game has a window. A headless one hears nothing of the Game
    /// View and shows no frames.
    pub view: InstanceView,
    /// What the game waits for before it starts.
    pub waits_for: Vec<PlayAwaitedValue>,
}

impl PlayInstanceStatus {
    /// Whether the game shows frames in the Game View and hears its input.
    pub fn has_window(&self) -> bool {
        self.view == InstanceView::Window
    }

    /// Whether the game waits for another before it starts.
    pub fn is_waiting(&self) -> bool {
        !self.waits_for.is_empty()
    }

    /// Whether the game runs, held still by a pause included, so it can have
    /// the focus.
    pub fn is_running(&self) -> bool {
        matches!(self.state, PlaySessionState::Playing | PlaySessionState::Paused)
    }
}

/// A value one game of Play waits for until another publishes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlayAwaitedValue {
    /// The name of the game that publishes it.
    pub instance: String,
    pub key: String,
}

/// One game for Play to start.
#[derive(Debug)]
struct GameStart {
    /// The game as its plan has it.
    instance: ResolvedInstance,
    /// The world the game starts in, which other games can start in too.
    world: Arc<NodeFile>,
}

/// What one game said, with the name and frame of the game.
#[derive(Debug)]
struct InstanceLog {
    instance: String,
    frame: u64,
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
    /// How long the games that wait have waited.
    playing_time: waiting::PlayingTime,
    /// The games of Play in the order of their plan, and outside Play the
    /// first one's alone. It is never empty.
    instances: Vec<instance::PlayInstance>,
    /// The index of the game the Game View and the panels show.
    focused: usize,
    game_view: GameViewSetup,
    /// The plan Play starts for the open project.
    plan_choice: plan_choice::PlanChoice,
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
