use crate::render_coordinator::VisibleRenderers;
use crate::viewport_contract::ViewportRenderer;
use crate::viewport_startup::{
    configure_viewport_project_assets, load_initial_world, project_supports_render,
};
use acacia_editor::{session::EditorSession, state::ConsoleEntry};

/// Native renderer construction belongs to the frontend; all four render
/// domains then receive the same project configuration through this path.
pub fn initialize_renderers(
    session: &mut EditorSession,
    visible: &mut VisibleRenderers,
    thumbnails: &mut ViewportRenderer,
) {
    crate::viewport_input::apply_active_tool(
        &mut visible.viewport,
        &session.snapshot().active_tool,
    );
    if session.project_path().is_empty() {
        return;
    }
    let project = std::path::PathBuf::from(session.project_path());
    if !project_supports_render(&project) {
        return;
    }
    for (renderer, source) in [
        (&mut visible.viewport, "viewport"),
        (&mut visible.game_view, "game view"),
        (&mut visible.asset_preview, "asset preview"),
        (thumbnails, "model thumbnails"),
    ] {
        if let Err(error) = configure_viewport_project_assets(renderer, &project) {
            session.push_console_entry(ConsoleEntry::error(error, source));
        }
    }
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        let result = crate::viewport_world::compile_project_renderer(&project).and_then(|config| {
            config.map_or(Ok(Vec::new()), |config| {
                visible.game_view.apply_authored_renderer(&config)
            })
        });
        match result {
            Ok(dropped) => {
                for message in dropped {
                    session.push_console_entry(ConsoleEntry::error(
                        format!("game view authored renderer: {message}"),
                        "game view",
                    ));
                }
            }
            Err(error) => session.push_console_entry(ConsoleEntry::error(
                format!("game view authored renderer failed: {error}"),
                "game view",
            )),
        }
    }
    match load_initial_world(session) {
        Ok(Some(world)) => {
            if let Err(error) = visible.viewport.set_world(&world) {
                session.push_console_entry(ConsoleEntry::error(
                    format!("viewport world load failed: {error}"),
                    "viewport",
                ));
            }
            if let Err(error) = visible.game_view.reload_runtime_world(&world) {
                session.push_console_entry(ConsoleEntry::error(
                    format!("game view world load failed: {error}"),
                    "game view",
                ));
            }
        }
        Ok(None) => {}
        Err(error) => session.push_console_entry(ConsoleEntry::error(
            format!("viewport world load failed: {error}"),
            "viewport",
        )),
    }
}
