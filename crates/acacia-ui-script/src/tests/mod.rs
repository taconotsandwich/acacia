// -----------------------------------------------------------------------
// The script-facing presentation surface, without a frame
//
// A test that runs the frame a script is scheduled in reaches input and
// paint, so it lives with the frame harness, in `systems::frame_tests`. These
// drive one pass or one proxy by hand and reach neither. The helpers both
// sides use are here.
// -----------------------------------------------------------------------

use acacia_ui_api::UiElementId;

use super::*;
use crate::test_support::*;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::action_stream::UiActionStream;

include!("actions.rs");
include!("proxy.rs");
