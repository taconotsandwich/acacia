use acacia_editor_host::viewport_startup::{configure_viewport_project_assets, load_initial_world};
use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;

use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::console::{push_console_error, push_missing_runtime_data_notice};
use super::floating_windows::FloatingWindows;
use super::gpu_context::EditorGpuContext;
use super::project_paths::loaded_project_root;
use super::viewport_surfaces::sync_viewport_view_mode;
use acacia_editor_host::model_thumbnails::THUMBNAIL_RENDER_SIZE;
use acacia_editor_host::render_coordinator::VisibleRenderers;

pub(super) struct StartupRenderers {
    visible: VisibleRenderers,
    thumbnail_renderer: ViewportRenderer,
}

impl StartupRenderers {
    pub(super) fn into_domains(self) -> (VisibleRenderers, ViewportRenderer) {
        (self.visible, self.thumbnail_renderer)
    }
}

pub(super) fn create_startup_renderers(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    gpu_context: Option<&EditorGpuContext>,
) -> StartupRenderers {
    let mut renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut asset_preview_renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut play_renderer =
        create_viewport_renderer(super::VIEWPORT_WIDTH, super::VIEWPORT_HEIGHT, gpu_context);
    let mut thumbnail_renderer =
        create_viewport_renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE, gpu_context);

    let active_tool = session.borrow().snapshot().active_tool;
    let index = acacia_editor_host::viewport_input::apply_active_tool(&mut renderer, &active_tool);
    super::viewport_surfaces::sync_active_tool_surfaces(window, floating_windows, index);

    if loaded_project_supports_render(session) {
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut renderer,
            "viewport",
        );
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut play_renderer,
            "game view",
        );
        apply_project_renderer_to_game_view(window, session, floating_windows, &mut play_renderer);
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut asset_preview_renderer,
            "asset preview",
        );
        configure_project_assets_for_renderer(
            window,
            session,
            floating_windows,
            &mut thumbnail_renderer,
            "model thumbnails",
        );
        load_startup_world(
            window,
            session,
            floating_windows,
            &mut renderer,
            &mut play_renderer,
        );
    }

    StartupRenderers {
        visible: VisibleRenderers {
            viewport: renderer,
            asset_preview: asset_preview_renderer,
            game_view: play_renderer,
        },
        thumbnail_renderer,
    }
}

fn create_viewport_renderer(
    width: u32,
    height: u32,
    gpu_context: Option<&EditorGpuContext>,
) -> ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    if let Some(gpu_context) = gpu_context {
        return ViewportRenderer::new_with_gpu(width, height, gpu_context.gpu().clone());
    }
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let _ = gpu_context;
    ViewportRenderer::new(width, height)
}

fn loaded_project_supports_render(session: &Rc<RefCell<EditorSession>>) -> bool {
    let Some(open_project_root) = loaded_project_root(session) else {
        return true;
    };
    acacia_editor_host::viewport_startup::project_supports_render(&open_project_root)
}

fn configure_project_assets_for_renderer(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    renderer: &mut ViewportRenderer,
    source: &str,
) {
    let Some(open_project_root) = loaded_project_root(session) else {
        return;
    };
    if let Err(err) = renderer.set_project_import_store(
        open_project_root.clone(),
        acacia_asset::ImportTarget::default(),
    ) {
        push_missing_runtime_data_notice(
            window,
            session,
            floating_windows,
            err.to_string(),
            source,
        );
        return;
    }
    renderer.set_project_root(open_project_root.clone());
    if let Err(err) = configure_viewport_project_assets(renderer, &open_project_root) {
        push_missing_runtime_data_notice(window, session, floating_windows, err, source);
    }
}

/// Give the Game View play-mode parity with built players: compile the project's
/// authored renderer and merge it into the game-view renderer once per project
/// load. Compile or merge failures land in the game-view console rather than
/// failing the editor, and an unauthored project changes nothing.
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn apply_project_renderer_to_game_view(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    play_renderer: &mut ViewportRenderer,
) {
    let Some(open_project_root) = loaded_project_root(session) else {
        return;
    };
    let outcome =
        crate::viewport_world::compile_project_renderer(&open_project_root).and_then(|config| {
            match config {
                Some(config) => play_renderer.apply_authored_renderer(&config),
                None => Ok(()),
            }
        });
    if let Err(err) = outcome {
        push_console_error(
            window,
            session,
            floating_windows,
            format!("game view authored renderer failed: {err}"),
            "game view",
        );
    }
}

/// Without the 3D rendering package there is no authored renderer to compile,
/// so the game view keeps the renderer it was created with.
#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
fn apply_project_renderer_to_game_view(
    _window: &MainWindow,
    _session: &Rc<RefCell<EditorSession>>,
    _floating_windows: &FloatingWindows,
    _play_renderer: &mut ViewportRenderer,
) {
}

fn load_startup_world(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    renderer: &mut ViewportRenderer,
    play_renderer: &mut ViewportRenderer,
) {
    match load_initial_world(&session.borrow()) {
        Ok(Some(world)) => {
            let loaded_viewport_mode = match renderer.set_world(&world) {
                Ok(()) => Some(renderer.view_mode()),
                Err(err) => {
                    push_console_error(
                        window,
                        session,
                        floating_windows,
                        format!("viewport world load failed: {err}"),
                        "viewport",
                    );
                    None
                }
            };
            if let Some(mode) = loaded_viewport_mode {
                sync_viewport_view_mode(window, floating_windows, mode);
            }
            if let Err(err) = play_renderer.reload_runtime_world(&world) {
                push_console_error(
                    window,
                    session,
                    floating_windows,
                    format!("game view world load failed: {err}"),
                    "game view",
                );
            }
        }
        Ok(None) => {}
        Err(err) => {
            push_console_error(
                window,
                session,
                floating_windows,
                format!("viewport world load failed: {err}"),
                "viewport",
            );
        }
    }
}
