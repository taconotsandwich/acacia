use super::unavailable::UnavailableWorldView;
use super::{WorldView, WorldViewConfiguration, WorldViews};

pub type WorldViewRendererCompiler =
    fn(&std::path::Path) -> Result<Option<Box<dyn WorldViewConfiguration>>, String>;

pub struct WorldViewFactory {
    pub package: &'static str,
    pub headless: fn(u32, u32) -> Box<dyn WorldView>,
    pub offscreen: fn() -> Result<WorldViews, String>,
    pub app: fn() -> acacia_app::App,
    pub compile_renderer: WorldViewRendererCompiler,
}

#[linkme::distributed_slice]
pub static WORLD_VIEW_FACTORIES: [WorldViewFactory];

pub fn create_headless_world_view(width: u32, height: u32) -> Box<dyn WorldView> {
    WORLD_VIEW_FACTORIES.first().map_or_else(
        || Box::new(UnavailableWorldView::new(width, height)) as Box<dyn WorldView>,
        |factory| (factory.headless)(width, height),
    )
}

pub fn create_offscreen_world_views() -> Result<WorldViews, String> {
    let factory = WORLD_VIEW_FACTORIES
        .first()
        .ok_or(crate::render_coordinator::NO_WORLD_VIEW)?;
    (factory.offscreen)()
}

pub fn create_world_view_app() -> acacia_app::App {
    WORLD_VIEW_FACTORIES
        .first()
        .map_or_else(acacia_app::App::new, |factory| (factory.app)())
}

pub fn compile_world_view_renderer(
    project: &std::path::Path,
) -> Result<Option<Box<dyn WorldViewConfiguration>>, String> {
    match WORLD_VIEW_FACTORIES.first() {
        Some(factory) => (factory.compile_renderer)(project),
        None => Ok(None),
    }
}
