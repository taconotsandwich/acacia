use crate::scene_view_mode;
use crate::viewport_contract::ViewportRenderer;
use crate::viewport_startup::{
    configure_viewport_project_assets, load_initial_world, project_supports_render,
};
use crate::world_view::{WorldView, WorldViews};
use acacia_editor::{session::EditorSession, state::ConsoleEntry};
use acacia_paths::AcaciaPaths;

/// The four renderers of the World View, before the editor schedules them.
pub struct Renderers {
    pub viewport: ViewportRenderer,
    pub asset_preview: ViewportRenderer,
    pub game_view: ViewportRenderer,
    pub thumbnails: ViewportRenderer,
}

impl Renderers {
    pub fn into_world_views(self) -> WorldViews {
        WorldViews {
            viewport: Box::new(self.viewport),
            asset_preview: Box::new(self.asset_preview),
            game_view: Box::new(self.game_view),
            thumbnails: Box::new(self.thumbnails),
        }
    }
}

/// Native renderer construction belongs to the frontend; all four render
/// domains then receive the same project configuration through this path.
pub fn initialize_renderers(
    session: &mut EditorSession,
    visible: &mut Renderers,
    user_paths: Option<&AcaciaPaths>,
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
        (&mut visible.thumbnails, "model thumbnails"),
    ] {
        if let Err(error) = configure_viewport_project_assets(renderer, &project) {
            session.push_console_entry(ConsoleEntry::error(error, source));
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
    WorldView::set_view_mode(
        &mut visible.viewport,
        saved.unwrap_or_else(|| scene_view_mode::project_default(&project)),
    );
    // The scene view and the Game View both draw with the project's authored
    // renderer. The editor camera names none, so the scene view takes the
    // project default, as any camera that names none does.
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    match crate::viewport_world::compile_project_renderer(&project) {
        Ok(Some(config)) => {
            for (renderer, source) in [
                (&mut visible.viewport, "viewport"),
                (&mut visible.game_view, "game view"),
            ] {
                match renderer.apply_authored_renderer(&config) {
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
        Err(error) => session.push_console_entry(ConsoleEntry::error(
            format!("authored renderer failed: {error}"),
            "viewport",
        )),
    }
    match load_initial_world(session) {
        Ok(Some(world)) => {
            if let Err(error) = visible.viewport.set_world(&world) {
                session.push_console_entry(ConsoleEntry::error(
                    format!("viewport world load failed: {error}"),
                    "viewport",
                ));
            }
            if let Err(error) = WorldView::reload_runtime_world(&mut visible.game_view, &world) {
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
