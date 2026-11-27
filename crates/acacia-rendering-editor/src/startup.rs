use crate::viewport::ViewportRenderer;
use acacia_editor_host::world_view::WorldViews;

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
