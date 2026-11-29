use super::EditorServices;
use crate::startup::renderers::initialize_renderers;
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
        let mut renderers = create_offscreen_world_views()?;
        let mut session = self.session.borrow_mut();
        initialize_renderers(
            &mut session,
            &mut renderers,
            self.dock.borrow().user_paths(),
        );
        let (visible, _thumbnails) = renderers.split();
        self.render.replace_renderers(visible);
        self.render.reflect_authoring(&session)
    }
}
