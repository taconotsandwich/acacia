use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::recent::LauncherService;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::dock::bind::DockState;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

#[cfg(feature = "editor-package-acacia-animation")]
use super::animation_actions::wire_animation_actions;
use super::app_state::ProfilerUiState;
use super::asset_actions::wire_asset_actions;
use super::build_actions::wire_build_actions;
use super::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};
use super::console_actions::wire_console_actions;
use super::game_view::wire_game_view_actions;
#[cfg(feature = "editor-package-acacia-graph")]
use super::graph_actions::wire_graph_actions;
use super::inspector_actions::wire_inspector_actions;
use super::play_actions::wire_play_actions;
use super::play_session::PlaySessionState;
use super::profiler_actions::wire_profiler_actions;
use super::project_actions::wire_project_actions;
use super::shell_actions::wire_shell_actions;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline_actions::wire_timeline_actions;
use super::toast::wire_toast_actions;
use super::world_actions::wire_world_actions;

/// Install every action callback declared on the [`EditorBridge`] global.
///
/// Keeping the registry outside `app.rs` lets the shell entry point stay focused
/// on startup lifetime while each action domain remains owned by its module.
pub(super) fn wire_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    launcher: &Rc<LauncherService>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    platform_build_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
) {
    wire_world_actions(
        window,
        host,
        play_backend,
        managed_editor,
        viewport_frame_requests,
        asset_preview_frame_requests,
    );

    wire_inspector_actions(
        window,
        host,
        play_backend,
        playing,
        asset_preview_frame_requests,
    );

    wire_project_actions(window, host, project_root, launcher);
    wire_shell_actions(window, host);
    wire_toast_actions(window);

    wire_play_actions(
        window,
        host,
        project_root,
        renderer,
        play_renderer,
        dock,
        play_backend,
        play_state,
        playing,
        paused,
        viewport_frame_requests,
        game_view_frame_requests,
        active_build,
        pending_play_after_build,
        &build_tx,
    );

    wire_build_actions(
        window,
        host,
        project_root,
        dock,
        active_build,
        &build_tx,
        &platform_build_tx,
    );

    wire_game_view_actions(window);
    #[cfg(feature = "editor-package-acacia-graph")]
    wire_graph_actions(window, host);

    #[cfg(feature = "editor-package-acacia-animation")]
    wire_animation_actions(window, host);
    #[cfg(feature = "editor-package-acacia-timeline")]
    wire_timeline_actions(window, host);
    wire_asset_actions(window, host, project_root, renderer);

    wire_console_actions(window, host, renderer);
    wire_profiler_actions(window, profiler_ui, renderer);
}
