use super::action_surface::ActionSurface;
#[cfg(feature = "editor-package-acacia-animation3d")]
use super::animation_actions::wire_animation_actions;
use super::asset_actions::wire_asset_actions;
#[cfg(all(
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-rendering3d"
))]
use super::asset_preview_input::wire_asset_preview_input;
use super::build_actions::wire_build_actions;
use super::console_actions::wire_console_actions;
use super::controls_logic::wire_controls_logic;
use super::dock_actions::wire_dock;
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
use super::viewport_input::wire_viewport_input;
use super::world_actions::wire_world_actions;
use super::ActionContext;

/// Install every action callback declared on the shared shell globals and the
/// per-panel contract globals.
///
/// Slint globals are per-component-instance, so this whole table runs once per
/// window the editor owns: the main window at startup and every floating panel
/// window as it is created. An installer that reached only the main window left
/// the same control inert once its panel was floated, which is why there is one
/// registry and no separate forwarding table.
///
/// Keeping the registry outside `app.rs` lets the shell entry point stay focused
/// on startup lifetime while each action domain remains owned by its module.
pub(super) fn wire_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    wire_world_actions(surface, actions);

    wire_inspector_actions(surface, actions);

    wire_project_actions(surface, actions);
    wire_shell_actions(surface, actions);
    actions.ui().toasts().wire_actions(surface);

    wire_play_actions(surface, actions);

    wire_build_actions(surface, actions);

    wire_game_view_actions(surface, actions);
    #[cfg(feature = "editor-package-acacia-graph")]
    wire_graph_actions(surface, actions);

    #[cfg(feature = "editor-package-acacia-animation3d")]
    wire_animation_actions(surface, actions);
    #[cfg(feature = "editor-package-acacia-timeline")]
    wire_timeline_actions(surface, actions);
    wire_asset_actions(surface, actions);

    wire_console_actions(surface, actions);
    wire_profiler_actions(surface, actions);

    wire_dock(surface, actions);
    wire_viewport_input(surface, actions);
    #[cfg(all(
        feature = "editor-package-acacia-ui",
        feature = "editor-package-acacia-rendering3d"
    ))]
    wire_asset_preview_input(surface, actions);

    // Stateless shared widget math, wired per window like every other installer.
    wire_controls_logic(surface);
}
