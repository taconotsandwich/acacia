// -----------------------------------------------------------------------
// The script-facing presentation surface, without a frame
//
// A test that runs the frame a script is scheduled in reaches input and
// paint, so it lives with the frame harness, in `systems::frame_tests`. These
// drive one pass or one proxy by hand and reach neither. The helpers both
// sides use are here.
// -----------------------------------------------------------------------

use acacia_ui_api::{UiCommandId, UiElementId};
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::action_stream::UiActionStream;

include!("actions.rs");
include!("proxy.rs");

/// The window every canvas here is placed on.
pub(crate) const WINDOW: u64 = PRIMARY_WINDOW_ID.0;
