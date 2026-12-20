use crate::scene_view_mode;
use crate::viewport_startup::{configure_viewport_project_assets, load_initial_world, project_supports_render};
use crate::world_view::{WorldViewConfiguration, WorldViewError, WorldViews};
use acacia_editor::{session::EditorSession, state::ConsoleEntry};
use acacia_paths::AcaciaPaths;

/// Native renderer construction belongs to the frontend; all four render
/// domains then receive the same project configuration through this path.
pub fn initialize_renderers(session: &mut EditorSession, visible: &mut WorldViews, user_paths: Option<&AcaciaPaths>) {
    let snapshot = session.snapshot();
    crate::viewport_input::apply_active_tool(&mut *visible.viewport, &snapshot.active_tool);
    visible
        .viewport
        .set_selection(&crate::world_view::view_selection(&snapshot));
    if session.project_path().is_empty() {
        return;
    }
    let project = std::path::PathBuf::from(session.project_path());
    if !project_supports_render(&project) {
        // Callers for projects without `acacia-rendering` register no views;
        // if views are passed directly, still bind their root so none stay rootless.
        for renderer in [
            &mut *visible.viewport,
            &mut *visible.game_view,
            &mut *visible.asset_preview,
            &mut *visible.thumbnails,
        ] {
            renderer.set_project_root(project.clone());
        }
        return;
    }
    for (renderer, source) in [
        (&mut *visible.viewport, "viewport"),
        (&mut *visible.game_view, "game view"),
        (&mut *visible.asset_preview, "asset preview"),
        (&mut *visible.thumbnails, "model thumbnails"),
    ] {
        if let Err(error) = configure_viewport_project_assets(renderer, &project) {
            session.push_console_entry(ConsoleEntry::error(error.to_string(), source));
        }
    }
    // The scene view opens in the user's last pick for the project, else in
    // the mode the project renders. Only the user changes it from here on.
    let saved = match user_paths
        .map(|paths| scene_view_mode::load(paths, &project))
        .transpose()
    {
        Ok(saved) => saved.flatten(),
        Err(error) => {
            session.push_console_entry(ConsoleEntry::error(
                format!("Rejected scene view mode: {error}"),
                "viewport",
            ));
            None
        }
    };
    visible
        .viewport
        .set_view_mode(saved.unwrap_or_else(|| scene_view_mode::project_default(&project)));
    apply_compiled_world_view_renderer(
        session,
        visible,
        crate::world_view::factory::compile_world_view_renderer(&project),
    );
    match load_initial_world(session) {
        Ok(Some(world)) => {
            if let Err(error) = visible.viewport.reload_world(&world) {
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

pub(crate) fn apply_compiled_world_view_renderer(
    session: &mut EditorSession,
    visible: &mut WorldViews,
    compiled: Result<Option<Box<dyn WorldViewConfiguration>>, WorldViewError>,
) {
    match compiled {
        Ok(Some(config)) => {
            for (renderer, source) in [
                (&mut *visible.viewport, "viewport"),
                (&mut *visible.game_view, "game view"),
            ] {
                match renderer.apply_renderer_configuration(&*config) {
                    Ok(dropped) => {
                        for message in dropped {
                            session.push_console_entry(ConsoleEntry::error(
                                format!("{source} authored renderer: {message}"),
                                source,
                            ));
                        }
                    }
                    Err(error) => session.push_console_entry(ConsoleEntry::error(
                        format!("{source} authored renderer failed: {error}"),
                        source,
                    )),
                }
            }
        }
        Ok(None) => {}
        Err(WorldViewError::MissingEditorImportManifest) => {
            tracing::info!(
                "skipping authored renderer startup configuration: editor import manifest is not yet present"
            );
            session.push_console_entry(ConsoleEntry::info(
                "Authored renderers are waiting for the project's first editor import; using default view renderers.",
                "viewport",
            ));
        }
        Err(error) => session.push_console_entry(ConsoleEntry::error(
            format!("authored renderer failed: {error}"),
            "viewport",
        )),
    }
}
