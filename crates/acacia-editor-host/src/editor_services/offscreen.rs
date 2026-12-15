use super::EditorServices;
use crate::startup::renderers::initialize_renderers;
use crate::viewport_startup::session_supports_render;
use crate::world_view::WorldViews;
use crate::world_view::factory::create_offscreen_world_views;

impl EditorServices {
    /// Give a headless session a device, with no window to show it in, the first
    /// time something asks to see a frame. Opening one is slow and a machine may
    /// have none, so a session that never captures never pays for it, and one
    /// that cannot open it says why at each capture without trying again.
    pub(crate) fn ensure_offscreen_renderers(&self) -> Result<(), String> {
        if !self.agentic_board.headless() {
            return Ok(());
        }
        self.offscreen_renderers
            .get_or_init(|| self.open_offscreen_renderers())
            .clone()
    }

    fn open_offscreen_renderers(&self) -> Result<(), String> {
        let mut session = self.session.borrow_mut();
        if !session_supports_render(&session) {
            return Err("this project does not enable acacia-rendering, so it has no frame to capture".into());
        }
        let renderers = create_offscreen_world_views().map_err(|error| error.to_string())?;
        self.install_offscreen_renderers(&mut session, renderers)
    }

    pub(crate) fn install_offscreen_renderers(
        &self,
        session: &mut acacia_editor::session::EditorSession,
        mut renderers: WorldViews,
    ) -> Result<(), String> {
        initialize_renderers(session, &mut renderers, self.dock.borrow().user_paths());
        let (visible, thumbnails) = renderers.split();
        let project_empty = session.project_path().is_empty();
        self.render
            .replace_renderers(visible, !project_empty && session.has_world());
        self.background.replace_thumbnail_renderer(thumbnails);
        // `initialize_renderers` loads the world for open projects; only a
        // project-less session still needs its world reflected into the views.
        if project_empty {
            self.render
                .reflect_authoring(session)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
