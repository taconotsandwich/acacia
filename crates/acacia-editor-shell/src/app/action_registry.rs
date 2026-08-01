use crate::MainWindow;

#[cfg(feature = "editor-package-acacia-animation3d")]
use super::animation_actions::wire_animation_actions;
use super::asset_actions::wire_asset_actions;
use super::build_actions::wire_build_actions;
use super::console_actions::wire_console_actions;
use super::controls_logic::wire_controls_logic;
use super::game_view::wire_game_view_actions;
#[cfg(feature = "editor-package-acacia-graph")]
use super::graph_actions::wire_graph_actions;
use super::inspector_actions::wire_inspector_actions;
use super::play_actions::wire_play_actions;
use super::profiler_actions::wire_profiler_actions;
use super::project_actions::wire_project_actions;
use super::shell_actions::wire_shell_actions;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline_actions::wire_timeline_actions;
use super::world_actions::wire_world_actions;
use super::ActionContext;

/// Install every action callback declared on the [`crate::EditorBridge`] global.
///
/// Keeping the registry outside `app.rs` lets the shell entry point stay focused
/// on startup lifetime while each action domain remains owned by its module.
pub(super) fn wire_actions(window: &MainWindow, actions: &ActionContext) {
    wire_world_actions(window, actions);

    wire_inspector_actions(window, actions);

    wire_project_actions(window, actions);
    wire_shell_actions(window, actions);
    actions.ui().toasts().wire_actions(window);

    wire_play_actions(window, actions);

    wire_build_actions(window, actions);

    wire_game_view_actions(window);
    #[cfg(feature = "editor-package-acacia-graph")]
    wire_graph_actions(window, actions);

    #[cfg(feature = "editor-package-acacia-animation3d")]
    wire_animation_actions(window, actions);
    #[cfg(feature = "editor-package-acacia-timeline")]
    wire_timeline_actions(window, actions);
    wire_asset_actions(window, actions);

    wire_console_actions(window, actions);
    wire_profiler_actions(window, actions);

    // Stateless shared widget math, wired per window like the asset drag helpers.
    wire_controls_logic(window);
}
